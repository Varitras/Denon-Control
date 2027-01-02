package io.github.varitras.denoncontrol.tiles

import android.os.SystemClock
import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import io.github.varitras.denoncontrol.core.SourceKind
import io.github.varitras.denoncontrol.core.SourceView
import io.github.varitras.denoncontrol.core.ZoneId
import io.github.varitras.denoncontrol.receiver.AppState
import io.github.varitras.denoncontrol.receiver.Notice
import io.github.varitras.denoncontrol.settings.AccentSource
import io.github.varitras.denoncontrol.settings.Background
import io.github.varitras.denoncontrol.settings.Brightness
import io.github.varitras.denoncontrol.settings.HomeSettings
import io.github.varitras.denoncontrol.settings.OpeningPage
import io.github.varitras.denoncontrol.settings.SettingsStore
import java.io.IOException
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext

/** What opens above a start page. */
sealed interface HomeSheet {
    data class Sources(val zone: ZoneId) : ValueSheet

    data object SoundModes : ValueSheet

    data object DiracSlots : ValueSheet

    data object Zone2 : ValueSheet

    data class Sleep(val zone: ZoneId) : ValueSheet

    data object Remote : HomeSheet
}

/** One of values the receiver told, so there is none before it did. */
sealed interface ValueSheet : HomeSheet

data class HomeState(
    /** `null` until read. */
    val settings: HomeSettings? = null,
    /** The page to open with is found; before that none may be shown. */
    val isOpened: Boolean = false,
    /** What the receiver has. */
    val offered: Set<TileKind> = TileKind.entries.toSet(),
    val isArranging: Boolean = false,
    val sheet: HomeSheet? = null,
    /** The tokens of the sources used last, the newest first. */
    val recentSources: List<String> = emptyList(),
    val cover: Cover? = null,
    /** There is room for the signal beside the tiles, so it is no page of its own. */
    val isSignalBeside: Boolean = false,
    /** The page of tiles shown last, `null` before there was one. */
    val tilesPage: PageId? = null,
    /** The page of tiles that goes with the source, in place of [tilesPage] until there is one. */
    val sourcePage: PageId? = null
) {
    /** The pages as this receiver fills them. */
    val pages: HomePages by lazy {
        val all = settings?.pages ?: HomePages()
        PageId.entries.fold(all) { pages, id -> pages.fittedTo(offered, id) }
    }

    /** The pages to turn to. */
    val shown: List<HomePage> by lazy { pages.shown.filter { it.id.hasTiles || !isSignalBeside } }

    /** The page to show; one hidden meanwhile gives way to the first. */
    val page: HomePage by lazy {
        // Only tiles are arranged, also where the signal lost its place beside them meanwhile.
        val saved = settings?.page?.takeIf { it.hasTiles || !(isSignalBeside || isArranging) }
        val wanted = saved ?: tilesPage ?: sourcePage
        shown.find { it.id == wanted } ?: shown.first()
    }
}

/**
 * The start pages: what lies on them, which one is shown, and what follows from the receiver's
 * reports in [connection]. Call it on the main thread. [afterwards] outlives this model and saves.
 * Without [isNewStart] the page shown last is there again, as the user left it.
 */
class HomeModel(
    private val connection: StateFlow<AppState>,
    private val store: SettingsStore,
    private val covers: Covers,
    isSoundOnly: (SourceKind) -> Boolean,
    private val tell: (Notice) -> Unit,
    private val afterwards: CoroutineScope,
    private val isNewStart: Boolean,
    private val disk: CoroutineDispatcher = Dispatchers.IO,
    clock: () -> Long = SystemClock::elapsedRealtime
) : ViewModel() {
    private val current = MutableStateFlow(HomeState())
    val state: StateFlow<HomeState> = current.asStateFlow()

    private val jump = PageJump(isSoundOnly, clock)

    /** Saves happen in the order of the changes. */
    private val turn = Mutex()

    private var receiver: String? = null
    private var source: String? = null

    private var coverAt: String? = null
    private var isUp = false
    private var loadingCover: Job? = null

    init {
        viewModelScope.launch {
            val saved = withContext(disk) { store.home }
            current.update { it.copy(settings = saved) }
            connection.collect(::follow)
        }
    }

    /** The user turned to the page himself. */
    fun turnTo(id: PageId) {
        jump.turned()
        show(id)
    }

    /** From the signal to the page of tiles shown before it; `false` on such a page. */
    fun back(): Boolean {
        if (current.value.page.id.hasTiles) return false
        val shown = current.value.shown
        turnTo((shown.find { it.id == current.value.tilesPage } ?: shown.first()).id)
        return true
    }

    /** The page saved stays the signal meanwhile, for a window that has no room for it again. */
    fun setSignalBeside(isBeside: Boolean) = current.update { it.copy(isSignalBeside = isBeside) }

    fun openSheet(sheet: HomeSheet) {
        jump.used()
        current.update { it.copy(sheet = sheet) }
    }

    fun closeSheet() = current.update { it.copy(sheet = null) }

    fun startArranging() {
        if (!current.value.page.id.hasTiles) return
        jump.used()
        current.update { it.copy(isArranging = true, sheet = null) }
    }

    fun endArranging() {
        change { it.copy(pages = it.pages.settled()) }
        current.update { it.copy(isArranging = false) }
    }

    fun add(kind: TileKind) = arrange { add(it, kind) }

    fun remove(kind: TileKind) = arrange { remove(it, kind) }

    fun resize(kind: TileKind) = arrange { resize(it, kind) }

    fun move(kind: TileKind, index: Int) = arrange { move(it, kind, index) }

    fun load(template: Template) = arrange { load(it, template, current.value.offered) }

    fun rename(name: String) = arrange { rename(it, name) }

    fun hidePage() = arrange { hide(it) }

    /** Shows a hidden page again and turns to it. */
    fun showPage(id: PageId) {
        arrange { show(id) }
        show(id)
    }

    /** Turns to the page and arranges it, one that was hidden, too. */
    fun arrangePage(id: PageId) {
        if (!id.hasTiles) return
        showPage(id)
        jump.turned()
        startArranging()
    }

    fun setFollowsSource(isWanted: Boolean) = change { it.copy(followsSource = isWanted) }

    fun setTakesCoverColour(isWanted: Boolean) = change { it.copy(takesCoverColour = isWanted) }

    fun setBrightness(brightness: Brightness) = change { it.copy(brightness = brightness) }

    fun setAccent(accent: AccentSource) = change { it.copy(accent = accent) }

    fun setBackground(background: Background) = change { it.copy(background = background) }

    fun setOpening(opening: OpeningPage) = change { it.copy(opening = opening) }

    fun undo() = change { it.copy(pages = it.pages.undo()) }

    private fun show(id: PageId) {
        val before = current.value.page.id
        val tilesPage = id.takeIf { it.hasTiles } ?: before.takeIf { it.hasTiles }
        if (tilesPage != null) current.update { it.copy(tilesPage = tilesPage) }
        change { it.copy(page = id) }
    }

    /** Changes the page shown, as it is shown. */
    private fun arrange(edit: HomePages.(PageId) -> HomePages) {
        val id = current.value.page.id
        change { it.copy(pages = it.pages.fittedTo(current.value.offered, id).edit(id)) }
    }

    private fun change(edit: (HomeSettings) -> HomeSettings) {
        val before = current.value.settings ?: return
        val after = edit(before)
        if (after == before) return
        current.update { it.copy(settings = after) }
        save { store.saveHome(after) }
    }

    private suspend fun follow(app: AppState) {
        open(app)
        val offered = offeredTiles(app.view)
        if (offered != current.value.offered) current.update { it.copy(offered = offered) }
        if (app.view?.main?.power == false) closeSheetOfMainZone()
        followReceiver(app.receiver)
        followSource(app)
        followCover(app)
    }

    /** The receiver arrives together with its last values, if they are known. */
    private fun open(app: AppState) {
        val settings = current.value.settings ?: return
        if (current.value.isOpened || app.receiver == null) return
        if (isNewStart) {
            val shown = current.value.pages.shown.map { it.id }
            show(jump.open(settings.opening, settings.page, app.view?.main?.source, shown))
        }
        app.view?.main?.source?.let(::suitTilesTo)
        current.update { it.copy(isOpened = true) }
    }

    /** What a zone that is off would refuse; the other zone plays on. */
    private fun closeSheetOfMainZone() {
        when (current.value.sheet) {
            HomeSheet.Sources(ZoneId.MAIN),
            HomeSheet.Sleep(ZoneId.MAIN),
            HomeSheet.SoundModes,
            HomeSheet.DiracSlots -> closeSheet()

            // The others are of zone 2, and the remote control says itself why it does nothing.
            else -> Unit
        }
    }

    private suspend fun followReceiver(name: String?) {
        if (name == receiver) return
        if (receiver != null) jump.receiverChanged()
        receiver = name
        source = null
        val recent = name?.let { withContext(disk) { store.recentSources(it) } }.orEmpty()
        current.update { it.copy(recentSources = recent) }
    }

    private fun followSource(app: AppState) {
        val state = current.value
        val conditions = JumpConditions(
            page = state.page.id,
            shown = state.shown.map { it.id },
            isWanted = state.settings?.followsSource == true,
            isArranging = state.isArranging,
            isChoosing = state.sheet != null
        )
        val isSignalSaved = state.settings?.page?.hasTiles == false
        jump.follow(app.source, conditions)?.let { target ->
            // Nobody left the signal, which only is no page in this window.
            if (state.isSignalBeside && isSignalSaved) {
                current.update { it.copy(tilesPage = target) }
            } else {
                show(target)
            }
        }
        val now = app.source ?: return
        if (jump.isFirst(now) || !state.isSignalBeside) suitTilesTo(now)
        if (now.token != source) used(now.token)
    }

    private fun suitTilesTo(source: SourceView) {
        val page = jump.pageFor(source)
        if (page != current.value.sourcePage) current.update { it.copy(sourcePage = page) }
    }

    private fun used(token: String) {
        source = token
        val name = receiver ?: return
        val recent = withUsedSource(current.value.recentSources, token)
        if (recent == current.value.recentSources) return
        current.update { it.copy(recentSources = recent) }
        save { store.saveRecentSources(name, recent) }
    }

    /** A picture that did not arrive is asked for again with the next connection. */
    private fun followCover(app: AppState) {
        val url = app.view?.playing?.coverUrl
        val isBack = app.connection.isUp && !isUp && current.value.cover == null
        isUp = app.connection.isUp
        if (url == coverAt && !isBack) return
        coverAt = url
        loadingCover?.cancel()
        current.update { it.copy(cover = url?.let(covers::kept)) }
        if (url == null || current.value.cover != null) return
        loadingCover = viewModelScope.launch {
            val cover = covers.get(url)
            current.update { it.copy(cover = cover) }
        }
    }

    private fun save(write: () -> Unit) {
        afterwards.launch {
            turn.withLock {
                try {
                    withContext(disk) { write() }
                } catch (_: IOException) {
                    tell(Notice.SettingsNotSaved)
                }
            }
        }
    }
}
