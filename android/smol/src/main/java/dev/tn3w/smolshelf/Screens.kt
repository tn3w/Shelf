@file:OptIn(ExperimentalMaterial3Api::class, ExperimentalFoundationApi::class)

package dev.tn3w.smolshelf

import androidx.activity.compose.BackHandler
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.clickable
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.grid.GridCells
import androidx.compose.foundation.lazy.grid.GridItemSpan
import androidx.compose.foundation.lazy.grid.LazyVerticalGrid
import androidx.compose.foundation.lazy.grid.items
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.ArrowBack
import androidx.compose.material.icons.automirrored.outlined.MenuBook
import androidx.compose.material.icons.filled.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlin.math.roundToInt

@Composable
fun rememberImporter(onImported: (Book) -> Unit): (Book?) -> Unit {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    var target by remember { mutableStateOf<Book?>(null) }
    val picker = ActivityResultContracts.OpenDocument()
    val launcher = rememberLauncherForActivityResult(picker) { uri ->
        val picked = uri ?: return@rememberLauncherForActivityResult
        scope.launch { importOrReport(context, picked, target)?.let(onImported) }
    }
    return { book ->
        target = book
        launcher.launch(arrayOf("*/*"))
    }
}

@Composable
fun BackButton(onBack: () -> Unit) {
    IconButton(onBack) {
        Icon(Icons.AutoMirrored.Filled.ArrowBack, stringResource(R.string.back))
    }
}

@Composable
fun LibraryScreen(onSearch: () -> Unit, onOpen: (Book) -> Unit) {
    val books by Library.books.collectAsState()
    val importing by Library.importing.collectAsState()
    val import = rememberImporter(onOpen)
    var selected by remember { mutableStateOf<Book?>(null) }
    val sorted =
        remember(books) { books.sortedByDescending { maxOf(it.opened, it.added) } }
    val recent = sorted.firstOrNull { it.file != null && it.opened > 0 }
    fun open(book: Book) {
        if (book.file == null) selected = book else onOpen(book)
    }
    Scaffold(
        topBar = {
            TopAppBar(
                title = {
                    Text(stringResource(R.string.app_name), fontFamily = FontFamily.Serif)
                },
                actions = {
                    IconButton(onSearch) {
                        Icon(Icons.Filled.Search, stringResource(R.string.search))
                    }
                },
            )
        },
        floatingActionButton = {
            ExtendedFloatingActionButton(
                onClick = { import(null) },
                icon = { Icon(Icons.Filled.Add, null) },
                text = { Text(stringResource(R.string.import_book)) },
            )
        },
    ) { padding ->
        Column(Modifier.padding(padding)) {
            if (importing) LinearProgressIndicator(Modifier.fillMaxWidth())
            if (books.isEmpty()) return@Column EmptyLibrary { import(null) }
            LazyVerticalGrid(
                GridCells.Adaptive(108.dp),
                contentPadding = PaddingValues(16.dp, 8.dp, 16.dp, 96.dp),
                horizontalArrangement = Arrangement.spacedBy(16.dp),
                verticalArrangement = Arrangement.spacedBy(20.dp),
            ) {
                if (recent != null) {
                    item(span = { GridItemSpan(maxLineSpan) }) {
                        ContinueCard(recent) { onOpen(recent) }
                    }
                }
                items(sorted, { it.id }) { book ->
                    BookTile(
                        book,
                        onClick = { open(book) },
                        onLongClick = { selected = book },
                    )
                }
            }
        }
    }
    selected?.let { book ->
        BookSheet(book, { selected = null }) {
            selected = null
            onOpen(it)
        }
    }
}

@Composable
private fun ContinueCard(book: Book, onOpen: () -> Unit) {
    Card(
        onOpen,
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
private fun EmptyLibrary(onImport: () -> Unit) {
    Column(
        Modifier.fillMaxSize().padding(32.dp),
        verticalArrangement = Arrangement.spacedBy(12.dp, Alignment.CenterVertically),
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        Icon(
            Icons.AutoMirrored.Outlined.MenuBook,
            null,
            Modifier.size(56.dp),
            MaterialTheme.colorScheme.primary,
        )
        Text(
            stringResource(R.string.empty_library),
            style = MaterialTheme.typography.titleLarge,
        )
        Text(
            stringResource(R.string.empty_library_hint),
            textAlign = TextAlign.Center,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
        )
        FilledTonalButton(onImport) { Text(stringResource(R.string.import_book)) }
    }
}

@Composable
private fun BookTile(book: Book, onClick: () -> Unit, onLongClick: () -> Unit) {
    Column(
        Modifier.combinedClickable(onClick = onClick, onLongClick = onLongClick),
        verticalArrangement = Arrangement.spacedBy(4.dp),
    ) {
        Cover(book.title, book.cover, Modifier.fillMaxWidth())
        if (book.progress > 0f) {
            LinearProgressIndicator(
                progress = { book.progress },
                modifier = Modifier.fillMaxWidth().padding(top = 2.dp),
                drawStopIndicator = {},
            )
        }
        Text(
            book.title,
            style = MaterialTheme.typography.titleSmall,
            maxLines = 2,
            overflow = TextOverflow.Ellipsis,
        )
        Text(
            book.author,
            style = MaterialTheme.typography.bodySmall,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
        )
    }
}

@Composable
fun SearchScreen(onBack: () -> Unit, onOpen: (Book) -> Unit) {
    BackHandler(onBack = onBack)
    var query by rememberSaveable { mutableStateOf("") }
    var selected by remember { mutableStateOf<Book?>(null) }
    val books by Library.books.collectAsState()
    val results by produceState<Result<List<Work>>?>(null, query) {
        delay(300)
        value = runCatching {
            if (query.isBlank()) Catalogue.popular() else Catalogue.search(query.trim())
        }
    }
    Scaffold(
        topBar = {
            Row(
                Modifier.statusBarsPadding().padding(4.dp, 8.dp, 16.dp, 8.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                BackButton(onBack)
                SearchField(query) { query = it }
            }
        },
    ) { padding ->
        val works = results?.getOrNull()
        LazyColumn(
            Modifier.padding(padding),
            contentPadding = PaddingValues(bottom = 24.dp),
        ) {
            item {
                if (results == null) LinearProgressIndicator(Modifier.fillMaxWidth())
                val message = when {
                    results?.isFailure == true -> R.string.offline
                    works?.isEmpty() == true -> R.string.no_results
                    query.isBlank() && works != null -> R.string.popular
                    else -> null
                }
                message?.let {
                    Text(
                        stringResource(it),
                        Modifier.padding(16.dp, 12.dp),
                        style = MaterialTheme.typography.titleSmall,
                        color = MaterialTheme.colorScheme.primary,
                    )
                }
            }
            items(works.orEmpty(), { it.id }) { work ->
                val saved = books.find { it.work == work.id }
                WorkRow(work, saved != null) { selected = saved ?: work.toBook() }
            }
        }
    }
    selected?.let { book ->
        BookSheet(book, { selected = null }) {
            selected = null
            onOpen(it)
        }
    }
}

@Composable
private fun RowScope.SearchField(query: String, onQuery: (String) -> Unit) {
    val focus = remember { FocusRequester() }
    val focusManager = LocalFocusManager.current
    LaunchedEffect(Unit) { if (query.isEmpty()) focus.requestFocus() }
    TextField(
        query,
        onQuery,
        Modifier.weight(1f).focusRequester(focus),
        placeholder = { Text(stringResource(R.string.search_hint)) },
        leadingIcon = { Icon(Icons.Filled.Search, null) },
        trailingIcon = {
            if (query.isNotEmpty()) {
                IconButton({ onQuery("") }) {
                    Icon(Icons.Filled.Close, stringResource(R.string.clear))
                }
            }
        },
        singleLine = true,
        shape = CircleShape,
        keyboardOptions = KeyboardOptions(imeAction = ImeAction.Search),
        keyboardActions = KeyboardActions { focusManager.clearFocus() },
        colors = TextFieldDefaults.colors(
            focusedIndicatorColor = Color.Transparent,
            unfocusedIndicatorColor = Color.Transparent,
        ),
    )
}

@Composable
private fun WorkRow(work: Work, saved: Boolean, onClick: () -> Unit) {
    Row(
        Modifier.fillMaxWidth().clickable(onClick = onClick).padding(16.dp, 8.dp),
        horizontalArrangement = Arrangement.spacedBy(16.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Cover(work.title, work.cover, Modifier.width(52.dp))
        Column(Modifier.weight(1f)) {
            Text(
                work.title,
                style = MaterialTheme.typography.titleMedium,
                maxLines = 2,
                overflow = TextOverflow.Ellipsis,
            )
            Text(
                byline(work.author, work.year),
                style = MaterialTheme.typography.bodyMedium,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
        }
        if (saved) {
            Icon(
                Icons.Filled.CheckCircle,
                stringResource(R.string.in_library),
                tint = MaterialTheme.colorScheme.primary,
            )
        }
    }
}

@Composable
fun BookSheet(book: Book, onDismiss: () -> Unit, onOpen: (Book) -> Unit) {
    val books by Library.books.collectAsState()
    val saved = books.find { it.id == book.id }
    val current = saved ?: book
    val import = rememberImporter(onOpen)
    var expanded by remember { mutableStateOf(false) }
    val work by produceState<Work?>(null, current.work) {
        val id = current.work ?: return@produceState
        value = runCatching { Catalogue.work(id, current.language) }.getOrNull()
    }
    ModalBottomSheet(onDismissRequest = onDismiss) {
        Column(
            Modifier.padding(24.dp, 0.dp, 24.dp, 32.dp),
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
            BookActions(book, saved, onOpen, { import(current) }, onDismiss)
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

private fun byline(author: String, year: Int?) =
    listOfNotNull(author.ifEmpty { null }, year?.toString()).joinToString(" · ")
