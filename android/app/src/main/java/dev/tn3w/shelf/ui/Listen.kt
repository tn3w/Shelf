package dev.tn3w.shelf.ui

import android.text.format.DateUtils
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts.OpenMultipleDocuments
import androidx.annotation.StringRes
import androidx.compose.animation.animateContentSize
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.KeyboardArrowLeft
import androidx.compose.material.icons.automirrored.rounded.KeyboardArrowRight
import androidx.compose.material.icons.automirrored.rounded.VolumeUp
import androidx.compose.material.icons.rounded.*
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import coil3.compose.AsyncImage
import dev.tn3w.shelf.AudiobookPlayer
import dev.tn3w.shelf.Narration
import dev.tn3w.shelf.Narrator
import dev.tn3w.shelf.Playback
import dev.tn3w.shelf.R
import dev.tn3w.shelf.data.AudioBookmark
import dev.tn3w.shelf.data.Audiobook
import dev.tn3w.shelf.data.SLEEP_MINUTES
import dev.tn3w.shelf.data.SPEECH_RATES
import dev.tn3w.shelf.data.Sleep
import dev.tn3w.shelf.data.toBook
import kotlin.math.roundToInt

private val SLEEP_OPTIONS =
    listOf(Sleep.Off) + SLEEP_MINUTES.map { Sleep.After(it) } + Sleep.ChapterEnd

private enum class Choosing { Speed, Sleep, Voice, Bookmarks }

/** The player: the book's cover, in the book's colours, over whatever is open. */
@Composable
fun ListenSheet(
    work: Int,
    title: String,
    narrator: Narrator,
    audiobooks: AudiobookPlayer,
    cover: ByteArray? = null,
    onSettings: () -> Unit,
    onDismiss: () -> Unit,
) {
    val speech by narrator.state.collectAsStateWithLifecycle()
    val audio by audiobooks.state.collectAsStateWithLifecycle()
    val isAudio = audio.work == work && (audio.busy || audio.failed)
    val state = if (isAudio) audio else speech
    val playback = if (isAudio) audiobooks else narrator
    val picker = rememberLauncherForActivityResult(OpenMultipleDocuments()) { uris ->
        if (uris.isNotEmpty()) audiobooks.attach(work, title, uris)
    }
    val saved by shelfViewModel().saved.collectAsStateWithLifecycle()
    val book = remember(saved, work) { saved?.firstOrNull { it.work == work }?.toBook() }
    CoverTheme(coverTone(book)) {
        Sheet(onDismiss) {
            Column(
                Modifier.fillMaxWidth(),
                horizontalAlignment = Alignment.CenterHorizontally,
                verticalArrangement = Arrangement.spacedBy(18.dp),
            ) {
                when {
                    cover != null -> AsyncImage(
                        cover,
                        contentDescription = null,
                        modifier = Modifier.width(148.dp).clip(Corners.cover),
                    )

                    book != null -> BookCover(book, 148.dp, lift = 18.dp)
                }
                Header(work, title, state)
                val failure = if (isAudio) R.string.no_audio else R.string.listen_failed
                when {
                    state.failed -> Hint(
                        stringResource(failure),
                        textAlign = TextAlign.Center,
                    )

                    state.work != work || !state.active -> Ring(
                        null,
                        Modifier.padding(28.dp),
                    )

                    else -> Player(state, playback, isAudio)
                }
                Row(Modifier.fillMaxWidth(), Arrangement.SpaceBetween) {
                    SheetAction(Icons.Rounded.Tune, R.string.voice_settings) {
                        onDismiss()
                        onSettings()
                    }
                    if (isAudio) {
                        SheetAction(Icons.Rounded.LinkOff, R.string.remove_audiobook) {
                            audiobooks.detach(work)
                            onDismiss()
                        }
                    } else {
                        SheetAction(Icons.Rounded.Headphones, R.string.add_audiobook) {
                            picker.launch(arrayOf("audio/*"))
                        }
                    }
                }
            }
        }
    }
}

/** What is being read aloud, shown in the dock: tap it to go back into the book. */
@Composable
fun NowPlaying(narrator: Narrator, audiobooks: AudiobookPlayer, onOpen: () -> Unit) {
    val speech by narrator.state.collectAsStateWithLifecycle()
    val audio by audiobooks.state.collectAsStateWithLifecycle()
    val isAudio = audio.busy
    val state = if (isAudio) audio else speech
    if (!state.busy) return
    val playback = if (isAudio) audiobooks else narrator
    val saved by shelfViewModel().saved.collectAsStateWithLifecycle()
    val book = remember(saved, state.work) {
        saved?.firstOrNull { it.work == state.work }?.toBook()
    }
    Row(
        Modifier.fillMaxWidth()
            .height(48.dp)
            .clip(CircleShape)
            .clickable(onClick = onOpen)
            .padding(start = 12.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(10.dp),
    ) {
        book?.let { BookCover(it, 26.dp, lift = 0.dp) }
        Column(Modifier.weight(1f)) {
            Text(
                state.title,
                style = Look.type.label,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
            if (state.chapter.isNotBlank()) {
                Text(
                    state.chapter,
                    color = Look.colors.soft,
                    style = Look.type.note,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
            }
        }
        val playing = state.playing
        IconAction(
            if (playing) Icons.Rounded.Pause else Icons.Rounded.PlayArrow,
            stringResource(if (playing) R.string.pause else R.string.play),
            tint = Look.colors.soft,
            onClick = playback::toggle,
        )
        val stop = stringResource(R.string.stop)
        val soft = Look.colors.soft
        IconAction(Icons.Rounded.Close, stop, tint = soft, onClick = playback::stop)
    }
}

@Composable
private fun Header(work: Int, title: String, state: Narration) {
    Column(horizontalAlignment = Alignment.CenterHorizontally) {
        val chapter = state.chapter.takeIf { state.work == work && it.isNotBlank() }
        Text(
            chapter ?: title,
            style = Look.type.heading,
            textAlign = TextAlign.Center,
            maxLines = 2,
            overflow = TextOverflow.Ellipsis,
        )
        if (chapter != null) Hint(title, textAlign = TextAlign.Center)
    }
}

@Composable
private fun SheetAction(icon: ImageVector, @StringRes label: Int, onClick: () -> Unit) =
    Pill(stringResource(label), icon = icon, kind = PillKind.Bare, onClick = onClick)

@Composable
private fun Player(state: Narration, playback: Playback, isAudio: Boolean) {
    if (state.text.isNotBlank()) {
        Text(
            state.text,
            Modifier.fillMaxWidth()
                .animateContentSize()
                .surface(Corners.well, Look.colors.sunken)
                .padding(16.dp),
            style = Look.type.body,
            maxLines = 4,
            overflow = TextOverflow.Ellipsis,
        )
    }
    if (playback is Narrator) VoiceStatus(state)
    Column {
        Progress(state, playback)
        Transport(state, playback, isAudio)
    }
    Options(state, playback)
}

@Composable
private fun VoiceStatus(state: Narration) {
    if (state.missingVoice) {
        return Hint(
            stringResource(R.string.voice_missing),
            color = Look.colors.danger,
            textAlign = TextAlign.Center,
        )
    }
    if (!state.characterVoices || !state.canVoiceCharacters) return
    val status = if (state.preparing) {
        stringResource(R.string.finding_speakers)
    } else {
        stringResource(R.string.speakers_found, state.speakers)
    }
    Row(
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        Icon(Icons.Rounded.Groups, null, Modifier.size(18.dp), Look.colors.soft)
        Hint("${stringResource(R.string.character_voices)} · $status")
    }
}

@Composable
private fun Progress(state: Narration, playback: Playback) {
    var dragging by remember { mutableStateOf<Float?>(null) }
    Scrubber(
        value = dragging ?: state.index.toFloat(),
        onChange = { dragging = it },
        range = 0f..maxOf(1, state.count - 1).toFloat(),
        onFinished = {
            dragging?.let { playback.seek(it.roundToInt()) }
            dragging = null
        },
    )
    Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceBetween) {
        val locale = LocalConfiguration.current.locales[0]
        val fraction = state.index.toFloat() / maxOf(1, state.count - 1)
        Hint(percentText(fraction, locale))
        Hint(stringResource(R.string.time_left, duration(state.secondsLeft, locale)))
    }
}

private val SPEECH_STEPS = listOf(
    Icons.AutoMirrored.Rounded.KeyboardArrowLeft to R.string.previous_sentence,
    Icons.AutoMirrored.Rounded.KeyboardArrowRight to R.string.next_sentence,
)
private val AUDIO_STEPS = listOf(
    Icons.Rounded.Replay10 to R.string.rewind,
    Icons.Rounded.Forward10 to R.string.fast_forward,
)

@Composable
private fun Transport(state: Narration, playback: Playback, isAudio: Boolean) {
    val (back, forward) = if (isAudio) AUDIO_STEPS else SPEECH_STEPS
    val colors = Look.colors
    Row(
        Modifier.fillMaxWidth().padding(top = 10.dp),
        horizontalArrangement = Arrangement.SpaceEvenly,
        verticalAlignment = Alignment.CenterVertically,
    ) {
        IconAction(
            Icons.Rounded.SkipPrevious, stringResource(R.string.previous_chapter),
            tint = colors.soft,
        ) { playback.skipChapter(-1) }
        IconAction(back.first, stringResource(back.second)) { playback.skip(-1) }
        val label = if (state.playing) R.string.pause else R.string.play
        val icon = if (state.playing) Icons.Rounded.Pause else Icons.Rounded.PlayArrow
        Box(
            Modifier.size(72.dp)
                .clip(CircleShape)
                .background(colors.accent)
                .clickable(role = Role.Button, onClick = playback::toggle),
            contentAlignment = Alignment.Center,
        ) { Icon(icon, stringResource(label), Modifier.size(38.dp), colors.onAccent) }
        IconAction(forward.first, stringResource(forward.second)) { playback.skip(1) }
        IconAction(
            Icons.Rounded.SkipNext, stringResource(R.string.next_chapter),
            tint = colors.soft,
        ) { playback.skipChapter(1) }
    }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun Options(state: Narration, playback: Playback) {
    var choosing by remember { mutableStateOf<Choosing?>(null) }
    fun toggle(option: Choosing) {
        choosing = option.takeIf { it != choosing }
    }
    val voices = state.voices.takeIf { playback is Narrator && it.size > 1 }.orEmpty()
    FlowRow(
        Modifier.fillMaxWidth(),
        horizontalArrangement = Arrangement.spacedBy(8.dp, Alignment.CenterHorizontally),
        verticalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        val speed = choosing == Choosing.Speed
        Tag(rateLabel(state.rate), selected = speed, icon = Icons.Rounded.Speed) {
            toggle(Choosing.Speed)
        }
        val sleep = when (state.sleep) {
            is Sleep.After -> DateUtils.formatElapsedTime(state.sleepLeftSeconds)
            Sleep.Off -> stringResource(R.string.sleep_timer)
            Sleep.ChapterEnd -> sleepLabel(state.sleep)
        }
        Tag(sleep, selected = choosing == Choosing.Sleep, icon = Icons.Rounded.Bedtime) {
            toggle(Choosing.Sleep)
        }
        if (playback is AudiobookPlayer) {
            AudioToggles(state, playback)
            BookmarksTag(state.work, choosing == Choosing.Bookmarks) {
                toggle(Choosing.Bookmarks)
            }
        }
        if (voices.isNotEmpty()) {
            val current = voices.firstOrNull { it.name == state.voice }
            val label = current?.label ?: stringResource(R.string.voice)
            val icon = Icons.Rounded.RecordVoiceOver
            Tag(label, selected = choosing == Choosing.Voice, icon = icon) {
                toggle(Choosing.Voice)
            }
        }
    }
    when (choosing) {
        Choosing.Speed -> Choices(SPEECH_RATES, { it == state.rate }, { rateLabel(it) }) {
            playback.setRate(it)
        }

        Choosing.Sleep ->
            Choices(SLEEP_OPTIONS, { it == state.sleep }, { sleepLabel(it) }) {
                playback.setSleep(it)
            }

        Choosing.Voice -> Choices(voices, { it.name == state.voice }, { it.label }) {
            (playback as? Narrator)?.setVoice(it.name)
        }

        Choosing.Bookmarks -> (playback as? AudiobookPlayer)?.let { Bookmarks(state, it) }

        null -> Unit
    }
}

@Composable
private fun AudioToggles(state: Narration, player: AudiobookPlayer) {
    val skip = stringResource(R.string.skip_silence)
    Tag(skip, selected = state.skipSilence, icon = Icons.Rounded.ContentCut) {
        player.setSkipSilence(!state.skipSilence)
    }
    val boost = stringResource(R.string.volume_boost)
    val loud = Icons.AutoMirrored.Rounded.VolumeUp
    Tag(boost, selected = state.boost, icon = loud) { player.setBoost(!state.boost) }
}

@Composable
private fun audiobookOf(work: Int): Audiobook? {
    val audiobooks by shelfViewModel().library.audiobooks
        .collectAsStateWithLifecycle(emptyMap())
    return audiobooks[work]
}

@Composable
private fun BookmarksTag(work: Int, selected: Boolean, onClick: () -> Unit) {
    val count = audiobookOf(work)?.bookmarks?.size ?: 0
    val label = stringResource(R.string.bookmarks)
    val text = if (count > 0) "$label · $count" else label
    Tag(text, selected = selected, icon = Icons.Rounded.BookmarkBorder, onClick = onClick)
}

@Composable
private fun Bookmarks(state: Narration, player: AudiobookPlayer) {
    val audiobook = audiobookOf(state.work) ?: return
    var note by rememberSaveable { mutableStateOf("") }
    val add = {
        player.addBookmark(note)
        note = ""
    }
    Column(Modifier.fillMaxWidth(), verticalArrangement = Arrangement.spacedBy(4.dp)) {
        Field(
            note,
            { note = it },
            hint = stringResource(R.string.bookmark_note),
            keyboard = KeyboardOptions(
                capitalization = KeyboardCapitalization.Sentences,
                imeAction = ImeAction.Done,
            ),
            onDone = add,
            trailing = {
                IconAction(
                    Icons.Rounded.BookmarkAdd,
                    stringResource(R.string.bookmark_at, elapsed(state.index)),
                    tint = Look.colors.accent,
                    onClick = add,
                )
            },
        )
        if (audiobook.bookmarks.isEmpty()) {
            Hint(
                stringResource(R.string.no_audio_bookmarks),
                Modifier.fillMaxWidth().padding(12.dp),
                textAlign = TextAlign.Center,
            )
        }
        audiobook.bookmarks.forEach { bookmark ->
            BookmarkRow(bookmark, audiobook.chapterTitleAt(bookmark.second), player)
        }
    }
}

@Composable
private fun BookmarkRow(
    bookmark: AudioBookmark,
    chapter: String,
    player: AudiobookPlayer,
) {
    val colors = Look.colors
    Row(
        Modifier.fillMaxWidth()
            .clip(Corners.well)
            .clickable(role = Role.Button) { player.seek(bookmark.second) }
            .padding(start = 12.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        Icon(Icons.Rounded.Bookmark, null, Modifier.size(18.dp), colors.accent)
        Column(Modifier.weight(1f).padding(vertical = 8.dp)) {
            val place = listOf(elapsed(bookmark.second), chapter)
            Text(
                place.filter(String::isNotBlank).joinToString(" · "),
                style = Look.type.label,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
            if (bookmark.note.isNotBlank()) Hint(bookmark.note)
        }
        IconAction(
            Icons.Rounded.Close,
            stringResource(R.string.remove_bookmark),
            tint = colors.soft,
        ) { player.removeBookmark(bookmark.second) }
    }
}

private fun elapsed(second: Int) = DateUtils.formatElapsedTime(second.toLong())

/** The values of one option, opened in place under the option itself. */
@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun <T> Choices(
    options: List<T>,
    isSelected: (T) -> Boolean,
    label: @Composable (T) -> String,
    onSelect: (T) -> Unit,
) = FlowRow(
    Modifier.fillMaxWidth().surface(Corners.well, Look.colors.sunken).padding(10.dp),
    horizontalArrangement = Arrangement.spacedBy(8.dp, Alignment.CenterHorizontally),
    verticalArrangement = Arrangement.spacedBy(8.dp),
) { options.forEach { Tag(label(it), selected = isSelected(it)) { onSelect(it) } } }

private fun rateLabel(rate: Float) = "${rate.toString().removeSuffix(".0")}×"

@Composable
private fun sleepLabel(option: Sleep) = when (option) {
    Sleep.Off -> stringResource(R.string.sleep_off)
    Sleep.ChapterEnd -> stringResource(R.string.sleep_chapter_end)
    is Sleep.After -> stringResource(R.string.sleep_minutes, option.minutes)
}
