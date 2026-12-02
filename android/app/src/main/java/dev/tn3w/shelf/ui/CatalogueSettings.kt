package dev.tn3w.shelf.ui

import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts.*
import androidx.compose.foundation.layout.*
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.*
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.*
import androidx.compose.ui.platform.*
import androidx.compose.ui.res.*
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import dev.tn3w.shelf.R
import dev.tn3w.shelf.data.*

@Composable
fun installedLanguages(): Set<String> {
    val viewModel = settingsViewModel()
    val revision by viewModel.packRevision.collectAsStateWithLifecycle()
    return produceState(emptySet(), revision) {
        value = viewModel.installedLanguages()
    }.value
}

@Composable
fun packInfos(language: String): List<PackInfo>? {
    val viewModel = settingsViewModel()
    val revision by viewModel.packRevision.collectAsStateWithLifecycle()
    return produceState<List<PackInfo>?>(null, language, revision) {
        value = viewModel.packs(language)
    }.value
}

@Composable
fun CatalogueSettings() {
    val viewModel = settingsViewModel()
    val (settings, update) = rememberSettings() ?: return
    val language = viewModel.bookLanguage(settings)
    val packs = packInfos(language)

    SettingsGroup(stringResource(R.string.catalogue_language)) {
        LanguageChips(
            listOf("") + LANGUAGES,
            settings.language,
            installed = installedLanguages(),
            autoLanguage = language,
        ) { chosen -> update { it.copy(language = chosen) } }
    }

    PackList(language, packs, settings.isOffline(LocalContext.current))
    HiddenBooks()
}

@Composable
private fun HiddenBooks() {
    val viewModel = settingsViewModel()
    val books = viewModel.hiddenBooks.collectAsStateWithLifecycle().value.orEmpty()
    var open by rememberSaveable { mutableStateOf(false) }
    val count = pluralStringResource(R.plurals.hidden_count, books.size, books.size)
    val title = stringResource(R.string.hidden_books)
    SettingsGroup(title, stringResource(R.string.hidden_books_hint)) {
        if (books.isEmpty()) return@SettingsGroup SettingRow(count)
        LinkRow(stringResource(R.string.review_hidden), count) { open = true }
    }
    if (!open || books.isEmpty()) return
    val showAll: @Composable () -> Unit = {
        Pill(stringResource(R.string.unhide_all), kind = PillKind.Bare) {
            viewModel.unhide(books.map { it.work }.toSet())
        }
    }
    Sheet({ open = false }, title, padded = false, action = showAll) {
        books.forEach { book ->
            SettingRow(book.title, book.author) {
                val label = stringResource(R.string.show_again)
                IconAction(Icons.Rounded.Visibility, label) {
                    viewModel.unhide(setOf(book.work))
                }
            }
        }
    }
}

@Composable
private fun PackList(language: String, packs: List<PackInfo>?, offline: Boolean) {
    val viewModel = settingsViewModel()
    val downloads by viewModel.downloads.collectAsStateWithLifecycle()
    var selected by rememberSaveable(language) { mutableStateOf(emptyList<String>()) }
    val storage = produceState(0L, packs, language) {
        value = viewModel.storage(language).first
    }.value
    val title = stringResource(R.string.packs_language, nativeName(language))
    SettingsGroup(title) {
        if (packs == null) return@SettingsGroup LoadingBar()
        fun pickable(info: PackInfo) = !offline && info.state == PackState.Available &&
            downloads["$language-${info.pack}"] == null
        val chosen = packs.filter { pickable(it) && it.pack in selected }
        if (chosen.isNotEmpty()) {
            DownloadSelectedRow(chosen) {
                chosen.forEach { viewModel.downloadPack(language, it.pack) }
                selected = emptyList()
            }
        }
        packs.forEach { info ->
            val label = stringResource(PACKS.getValue(info.pack))
            if (pickable(info)) {
                return@forEach TickRow(label, packSize(info), info.pack in selected) {
                    selected = selected.toggled(info.pack)
                }
            }
            PackRow(
                info,
                downloads["$language-${info.pack}"],
                offline,
                onDownload = { viewModel.downloadPack(language, info.pack) },
                onRemove = { viewModel.removePacks(language, info.pack) },
            )
        }
        val pending = packs.filter { it.state != PackState.Installed }
        val pendingBytes = pending.sumOf { it.bytes }
        Rule(Modifier.padding(horizontal = ScreenPadding, vertical = 6.dp))
        if (!offline && pendingBytes > 0) {
            ActionRow(
                R.string.download_all_short, Icons.Rounded.Download, bytes(pendingBytes),
            ) { pending.forEach { viewModel.downloadPack(language, it.pack) } }
        } else if (storage > 0) {
            ActionRow(R.string.delete_all, Icons.Rounded.Delete) {
                viewModel.removePacks(language)
            }
        }
        if (!offline) CatalogueCheck(language)
        AdvancedRow(language)
    }
}

fun <T> List<T>.toggled(item: T) = if (item in this) this - item else this + item

@Composable
fun packSize(info: PackInfo) = if (info.bytes > 0) bytes(info.bytes) else "–"

@Composable
private fun DownloadSelectedRow(chosen: List<PackInfo>, onClick: () -> Unit) {
    val count = pluralStringResource(R.plurals.selected_count, chosen.size, chosen.size)
    val summary = "$count · ${bytes(chosen.sumOf { it.bytes })}"
    val title = R.string.download_selected_short
    ActionRow(title, Icons.Rounded.Download, summary, onClick = onClick)
}

@Composable
private fun AdvancedRow(language: String) {
    val settings = loadedSettings() ?: return
    var open by rememberSaveable { mutableStateOf(false) }
    val title = stringResource(R.string.advanced)
    LinkRow(title, stringResource(R.string.advanced_hint)) { open = true }
    if (!open) return
    Sheet({ open = false }, title, padded = false) { SourceRows(language, settings) }
}

@Composable
fun CatalogueRelease() {
    val viewModel = settingsViewModel()
    val settings = loadedSettings() ?: return
    val language = viewModel.bookLanguage(settings)
    val (storage, release) = produceState(0L to "", language) {
        value = viewModel.storage(language)
    }.value
    val details = listOfNotNull(
        release.ifEmpty { null }?.let { stringResource(R.string.release_date, it) },
        stringResource(R.string.storage_used, bytes(storage)),
    )
    val note = stringResource(LIBRARY_NOTES[language] ?: R.string.open_library_note)
    val summary = details.joinToString(" · ") + "\n" + note
    SettingRow(stringResource(R.string.catalogue), summary)
}

@Composable
private fun CatalogueCheck(language: String) {
    val viewModel = settingsViewModel()
    val (busy, status) = actionStatus(SettingsAction.CatalogueCheck)
    ActionRow(R.string.check_catalogue, Icons.Rounded.Refresh, status, busy) {
        viewModel.checkCatalogue(language)
    }
}

private val LIBRARY_NOTES = mapOf(
    "de" to R.string.dnb_note,
    "et" to R.string.erb_note,
    "sv" to R.string.libris_note,
    "pl" to R.string.bnp_note,
    "cs" to R.string.nkp_note,
    "ko" to R.string.nlk_note,
    "fi" to R.string.fennica_note,
)

@Composable
fun SourceRows(language: String, settings: Settings) {
    val viewModel = settingsViewModel()
    val (_, importStatus) = actionStatus(SettingsAction.CatalogueImport)
    var editing by rememberSaveable { mutableStateOf(false) }
    val picker = rememberLauncherForActivityResult(OpenMultipleDocuments()) { uris ->
        if (uris.isNotEmpty()) viewModel.importCatalogue(language, uris)
    }

    val source = settings.catalogueSource.ifEmpty { REPOSITORY }
    LinkRow(stringResource(R.string.catalogue_source), source.removePrefix("https://")) {
        editing = true
    }
    ActionRow(
        R.string.import_catalogue,
        Icons.Rounded.FileOpen,
        importStatus,
    ) { picker.launch(arrayOf("*/*")) }
    if (!editing) return
    AddressSheet(
        R.string.catalogue_source,
        R.string.catalogue_source_hint,
        settings.catalogueSource,
        REPOSITORY,
        ::isValidSource,
        onDismiss = { editing = false },
    ) { viewModel.changeCatalogueSource(it) }
}

@Composable
private fun PackRow(
    info: PackInfo,
    download: Download?,
    offline: Boolean,
    onDownload: () -> Unit,
    onRemove: () -> Unit,
) {
    val label = stringResource(PACKS.getValue(info.pack))
    val size = if (info.bytes > 0) " · ${bytes(info.bytes)}" else ""
    SettingRow(label, stringResource(info.state.label) + size) {
        PackAction(label, download, info.state, offline, onDownload, onRemove)
    }
}
