@file:OptIn(ExperimentalMaterial3Api::class)

package dev.tn3w.smolshelf

import android.graphics.Bitmap
import android.text.format.DateUtils
import android.widget.Toast
import androidx.activity.compose.BackHandler
import androidx.compose.animation.animateColorAsState
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.List
import androidx.compose.material.icons.filled.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.shadow
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.collectLatest
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import kotlin.math.roundToInt

private const val SKIP = 30_000

@Composable
fun ReaderScreen(id: String, onBack: () -> Unit) {
    BackHandler(onBack = onBack)
    val books by Library.books.collectAsState()
    val book = books.find { it.id == id }
    LaunchedEffect(id) {
        Library.update(id) { it.copy(opened = System.currentTimeMillis()) }
    }
    if (book?.file == null) return LaunchedEffect(Unit) { onBack() }
    if (book.isAudio) AudioScreen(book, onBack) else TextScreen(book, onBack)
}

@Composable
private fun TextScreen(book: Book, onBack: () -> Unit) {
    val document by produceState<Result<Document>?>(null, book.file) {
        val result =
            withContext(Dispatchers.IO) {
                runCatching { openDocument(Library.file(book)) }
            }
        value = result
        awaitDispose { result.getOrNull()?.close() }
    }
    val loaded = document?.getOrNull()
    val state = rememberLazyListState(book.position)
    Scaffold(
        topBar = { ReaderTopBar(book, loaded, state, onBack) },
        bottomBar = { if (loaded != null) ReaderBar(book, loaded, state) },
    ) { padding ->
        Box(Modifier.fillMaxSize().padding(padding), Alignment.Center) {
            when {
                document == null -> CircularProgressIndicator()
                loaded == null -> Text(stringResource(R.string.open_failed))
                else -> Pages(book, loaded, state)
            }
        }
    }
}

@Composable
private fun ReaderTopBar(
    book: Book,
    document: Document?,
    state: LazyListState,
    onBack: () -> Unit,
) {
    var sheet by remember { mutableStateOf<String?>(null) }
    val chapter by remember(document) {
        derivedStateOf { document?.chapterAt(state.firstVisibleItemIndex) }
    }
    TopAppBar(
        title = {
            Column {
                Text(
                    book.title,
                    style = MaterialTheme.typography.titleMedium,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
                chapter?.let {
                    Text(
                        it.title,
                        style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                }
            }
        },
        navigationIcon = { BackButton(onBack) },
        actions = {
            if (document?.chapters?.isNotEmpty() == true) {
                IconButton({ sheet = "contents" }) {
                    val label = stringResource(R.string.contents)
                    Icon(Icons.AutoMirrored.Filled.List, label)
                }
            }
            if (document?.isText == true) {
                IconButton({ sheet = "size" }) {
                    Icon(Icons.Filled.FormatSize, stringResource(R.string.text_size))
                }
            }
        },
    )
    if (document == null) return
    when (sheet) {
        "contents" -> Contents(document, state, chapter) { sheet = null }
        "size" -> TextSize { sheet = null }
    }
}

@Composable
private fun Pages(book: Book, document: Document, state: LazyListState) {
    val playback by Player.state.collectAsState()
    val active = playback.book == book.id
    val current = if (active) playback.block else -1
    LaunchedEffect(current) {
        val visible = state.layoutInfo.visibleItemsInfo.map { it.index }.dropLast(1)
        if (current >= 0 && current !in visible) state.animateScrollToItem(current)
    }
    LaunchedEffect(state) {
        snapshotFlow { state.firstVisibleItemIndex }.collectLatest { index ->
            delay(1000)
            Library.update(book.id) {
                it.copy(position = index, total = document.blocks.size)
            }
        }
    }
    LazyColumn(
        Modifier.fillMaxSize(),
        state,
        PaddingValues(vertical = 16.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        itemsIndexed(document.blocks) { index, block ->
            when (block) {
                is Block.Text -> Paragraph(
                    block, index == current,
                    active && playback.playing,
                ) {
                    Player.jump(index)
                }

                is Block.Image -> PageImage(document, block.key)
            }
        }
    }
}

@Composable
private fun Paragraph(
    block: Block.Text,
    highlighted: Boolean,
    tappable: Boolean,
    onClick: () -> Unit,
) {
    val size = Settings.textSize
    val highlight = MaterialTheme.colorScheme.primaryContainer
    val target = if (highlighted) highlight else Color.Transparent
    val background by animateColorAsState(target)
    Text(
        block.text,
        Modifier
            .widthIn(max = 680.dp)
            .fillMaxWidth()
            .padding(horizontal = 12.dp)
            .clip(RoundedCornerShape(8.dp))
            .background(background)
            .clickable(tappable, onClick = onClick)
            .padding(12.dp, if (block.heading) 20.dp else 6.dp),
        fontFamily = FontFamily.Serif,
        fontSize = size.sp,
        lineHeight = (size * 1.55f).sp,
    )
}

@Composable
private fun PageImage(document: Document, key: String) {
    BoxWithConstraints(Modifier.fillMaxWidth().padding(vertical = 4.dp)) {
        val width = constraints.maxWidth
        val bitmap by produceState<Bitmap?>(null, key) {
            value = withContext(Dispatchers.IO) {
                runCatching { document.image(key, width) }.getOrNull()
            }
        }
        val image = bitmap ?: return@BoxWithConstraints Spacer(Modifier.height(320.dp))
        val ratio = image.width / image.height.toFloat()
        val fill = image.width * 2 >= width
        Image(
            image.asImageBitmap(),
            null,
            if (fill) {
                Modifier.fillMaxWidth().aspectRatio(ratio)
            } else {
                Modifier.align(Alignment.Center)
            },
        )
    }
}

@Composable
private fun ReaderBar(book: Book, document: Document, state: LazyListState) {
    val playback by Player.state.collectAsState()
    val playing = playback.book == book.id && playback.playing
    val progress by remember(document) {
        derivedStateOf {
            (state.firstVisibleItemIndex + 1f) /
                document.blocks.size.coerceAtLeast(1)
        }
    }
    fun toggle() {
        if (playing) return Player.pause()
        val visible = state.layoutInfo.visibleItemsInfo.map { it.index }
        val paused = playback.block.takeIf { playback.book == book.id && it in visible }
        Player.speak(book, document, paused ?: state.firstVisibleItemIndex)
    }
    Surface(color = MaterialTheme.colorScheme.surfaceContainer) {
        Column(Modifier.navigationBarsPadding()) {
            LinearProgressIndicator(
                progress = { progress },
                modifier = Modifier.fillMaxWidth(),
                gapSize = 0.dp,
                drawStopIndicator = {},
            )
            Row(
                Modifier.fillMaxWidth().heightIn(min = 64.dp).padding(horizontal = 16.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Text(
                    "${(progress * 100).roundToInt()}%",
                    Modifier.weight(1f),
                    style = MaterialTheme.typography.labelLarge,
                )
                if (!document.isText) return@Row
                RateButton()
                FilledIconButton(::toggle, Modifier.size(48.dp)) {
                    PlayIcon(playing, R.string.read_aloud)
                }
            }
        }
    }
}

@Composable
private fun PlayIcon(playing: Boolean, label: Int) {
    if (playing) {
        Icon(Icons.Filled.Pause, stringResource(R.string.pause))
    } else {
        Icon(Icons.Filled.PlayArrow, stringResource(label))
    }
}

@Composable
private fun RateButton() {
    TextButton(Player::changeRate) {
        Text("${Settings.rate.toString().removeSuffix(".0")}×")
    }
}

@Composable
private fun TextSize(onDismiss: () -> Unit) {
    ModalBottomSheet(onDismissRequest = onDismiss) {
        Column(
            Modifier.navigationBarsPadding().padding(24.dp, 0.dp, 24.dp, 24.dp),
            verticalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            Text(
                stringResource(R.string.text_size),
                style = MaterialTheme.typography.titleMedium,
            )
            Text(
                stringResource(R.string.text_sample),
                fontFamily = FontFamily.Serif,
                fontSize = Settings.textSize.sp,
                lineHeight = (Settings.textSize * 1.55f).sp,
            )
            Slider(
                Settings.textSize,
                Settings::changeTextSize,
                valueRange = MIN_TEXT_SIZE..MAX_TEXT_SIZE,
                steps = (MAX_TEXT_SIZE - MIN_TEXT_SIZE).toInt() - 1,
            )
        }
    }
}

@Composable
private fun Contents(
    document: Document,
    state: LazyListState,
    current: Chapter?,
    onDismiss: () -> Unit,
) {
    val scope = rememberCoroutineScope()
    val list = rememberLazyListState(document.chapters.indexOf(current).coerceAtLeast(0))
    val highlight = MaterialTheme.colorScheme.primary
    ModalBottomSheet(onDismissRequest = onDismiss) {
        Text(
            stringResource(R.string.contents),
            Modifier.padding(24.dp, 0.dp, 24.dp, 8.dp),
            style = MaterialTheme.typography.titleMedium,
        )
        LazyColumn(
            Modifier.navigationBarsPadding(),
            state = list,
            contentPadding = PaddingValues(bottom = 24.dp),
        ) {
            items(document.chapters) { chapter ->
                val selected = chapter == current
                Text(
                    chapter.title,
                    Modifier
                        .fillMaxWidth()
                        .clickable {
                            onDismiss()
                            scope.launch { state.scrollToItem(chapter.block) }
                            if (Player.state.value.playing) Player.jump(chapter.block)
                        }
                        .padding(24.dp, 14.dp),
                    color = if (selected) highlight else Color.Unspecified,
                    fontWeight = if (selected) FontWeight.Bold else null,
                )
            }
        }
    }
}

@Composable
private fun AudioScreen(book: Book, onBack: () -> Unit) {
    val context = LocalContext.current
    val playback by Player.state.collectAsState()
    val active = playback.book == book.id
    var position by remember { mutableIntStateOf(book.position) }
    var dragging by remember { mutableStateOf(false) }
    val duration = if (active) Player.duration else book.total
    LaunchedEffect(active, playback.playing) {
        while (active) {
            if (!dragging) position = Player.position
            delay(500)
        }
    }
    fun seek(target: Int) {
        position = target.coerceIn(0, duration)
        if (active) return Player.seekTo(position)
        Library.update(book.id) { it.copy(position = position) }
    }
    fun toggle() {
        if (active) return Player.toggle()
        runCatching { Player.listen(book.copy(position = position)) }.onFailure {
            Player.stop()
            Toast.makeText(context, R.string.open_failed, Toast.LENGTH_LONG).show()
        }
    }
    Scaffold(topBar = {
        TopAppBar(title = {}, navigationIcon = { BackButton(onBack) })
    }) {
        Column(
            Modifier.fillMaxSize().padding(it).padding(32.dp, 0.dp, 32.dp, 32.dp),
            verticalArrangement = Arrangement.spacedBy(8.dp, Alignment.CenterVertically),
            horizontalAlignment = Alignment.CenterHorizontally,
        ) {
            Cover(
                book.title,
                book.cover,
                Modifier
                    .fillMaxWidth(0.66f)
                    .widthIn(max = 300.dp)
                    .shadow(16.dp, RoundedCornerShape(6.dp)),
            )
            Spacer(Modifier.height(24.dp))
            Text(
                book.title,
                style = MaterialTheme.typography.headlineSmall,
                fontFamily = FontFamily.Serif,
                textAlign = TextAlign.Center,
            )
            Text(book.author, color = MaterialTheme.colorScheme.onSurfaceVariant)
            Spacer(Modifier.height(16.dp))
            Slider(
                position.toFloat(),
                { value ->
                    dragging = true
                    position = value.roundToInt()
                },
                valueRange = 0f..duration.coerceAtLeast(1).toFloat(),
                onValueChangeFinished = {
                    dragging = false
                    seek(position)
                },
            )
            Row(Modifier.fillMaxWidth(), Arrangement.SpaceBetween) {
                Text(time(position), style = MaterialTheme.typography.labelMedium)
                Text(time(duration), style = MaterialTheme.typography.labelMedium)
            }
            Row(
                horizontalArrangement = Arrangement.spacedBy(24.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                IconButton({ seek(position - SKIP) }) {
                    Icon(Icons.Filled.Replay30, stringResource(R.string.rewind))
                }
                LargeFloatingActionButton(::toggle) {
                    PlayIcon(active && playback.playing, R.string.play)
                }
                IconButton({ seek(position + SKIP) }) {
                    Icon(Icons.Filled.Forward30, stringResource(R.string.forward))
                }
            }
            RateButton()
        }
    }
}

private fun time(milliseconds: Int) = DateUtils.formatElapsedTime(milliseconds / 1000L)
