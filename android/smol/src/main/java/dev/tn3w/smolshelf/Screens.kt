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
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.lazy.LazyRow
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
import androidx.compose.ui.platform.LocalConfiguration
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
fun HomeScreen(onSearch: () -> Unit, onOpen: (Book) -> Unit) {
    val books by Library.books.collectAsState()
    val importing by Library.importing.collectAsState()
    val import = rememberImporter(onOpen)
    var selected by remember { mutableStateOf<Book?>(null) }
    var tag by rememberSaveable { mutableStateOf<String?>(null) }
    val sorted =
        remember(books) { books.sortedByDescending { maxOf(it.opened, it.added) } }
    val recent = sorted.firstOrNull { it.file != null && it.opened > 0 }
    val seeds = remember(books) { sorted.mapNotNull { it.work } }
    val forYou =
        load(seeds) { if (seeds.isEmpty()) emptyList() else Catalogue.recommend(seeds) }
    val tags = load { Catalogue.tags() }
    val explore = load(tag) { Catalogue.popular(tag) }
    val columns = (LocalConfiguration.current.screenWidthDp - 16) / 124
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
            if (books.isEmpty()) return@Scaffold
            ExtendedFloatingActionButton(
                onClick = { import(null) },
                icon = { Icon(Icons.Filled.Add, null) },
                text = { Text(stringResource(R.string.import_book)) },
            )
        },
    ) { padding ->
        LazyColumn(
            Modifier.padding(padding),
            contentPadding = PaddingValues(bottom = 96.dp),
        ) {
            if (importing) item { LinearProgressIndicator(Modifier.fillMaxWidth()) }
            recent?.let { book -> item { ContinueCard(book) { onOpen(book) } } }
            item { Section(stringResource(R.string.library)) }
            item {
                if (books.isEmpty()) return@item EmptyLibrary { import(null) }
                LibraryShelf(sorted, ::open) { selected = it }
            }
            if (forYou.result?.getOrNull()?.isNotEmpty() == true) {
                item { Section(stringResource(R.string.for_you)) }
                item { WorkShelf(forYou) { selected = it.toBook() } }
            }
            item { Section(stringResource(R.string.explore)) }
            item { TagChips(tags.result?.getOrNull().orEmpty(), tag) { tag = it } }
            exploreGrid(explore, columns.coerceAtLeast(2)) { selected = it.toBook() }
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
private fun LibraryShelf(
    books: List<Book>,
    onOpen: (Book) -> Unit,
    onSelect: (Book) -> Unit,
) {
    LazyRow(
        contentPadding = PaddingValues(horizontal = 16.dp),
        horizontalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        items(books, { it.id }) { book ->
            Tile(
                book.title,
                book.author,
                book.cover,
                Modifier.width(112.dp),
                book.progress,
                onLongClick = { onSelect(book) },
            ) { onOpen(book) }
        }
    }
}

@Composable
private fun TagChips(tags: List<Tag>, selected: String?, onSelect: (String?) -> Unit) {
    val all = Tag("", stringResource(R.string.all))
    LazyRow(
        contentPadding = PaddingValues(horizontal = 16.dp),
        horizontalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        items(listOf(all) + tags, { it.slug }) { tag ->
            FilterChip(
                selected = tag.slug == selected.orEmpty(),
                onClick = { onSelect(tag.slug.ifEmpty { null }) },
                label = { Text(tag.label) },
            )
        }
    }
}

private fun LazyListScope.exploreGrid(
    works: Load<List<Work>>,
    columns: Int,
    onSelect: (Work) -> Unit,
) {
    val result = works.result
    if (result == null || result.isFailure) return item { WorkShelf(works, onSelect) }
    items(result.getOrThrow().chunked(columns)) { row ->
        Row(
            Modifier.padding(16.dp, 8.dp),
            horizontalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            for (work in row) {
                Tile(work.title, work.author, work.cover, Modifier.weight(1f)) {
                    onSelect(work)
                }
            }
            repeat(columns - row.size) { Spacer(Modifier.weight(1f)) }
        }
    }
}

@Composable
private fun EmptyLibrary(onImport: () -> Unit) {
    Card(
        Modifier.fillMaxWidth().padding(horizontal = 16.dp),
        colors = CardDefaults.cardColors(MaterialTheme.colorScheme.surfaceContainer),
    ) {
        Row(
            Modifier.padding(20.dp),
            horizontalArrangement = Arrangement.spacedBy(16.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Icon(
                Icons.AutoMirrored.Outlined.MenuBook,
                null,
                Modifier.size(40.dp),
                MaterialTheme.colorScheme.primary,
            )
            Text(
                stringResource(R.string.empty_library_hint),
                Modifier.weight(1f),
                style = MaterialTheme.typography.bodyMedium,
            )
            FilledTonalButton(onImport) { Text(stringResource(R.string.import_book)) }
        }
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
