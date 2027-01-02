package io.github.varitras.denoncontrol.ui

import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.AnimatedContentTransitionScope
import androidx.compose.animation.AnimatedVisibilityScope
import androidx.compose.animation.ContentTransform
import androidx.compose.animation.ExperimentalSharedTransitionApi
import androidx.compose.animation.SharedTransitionLayout
import androidx.compose.animation.SharedTransitionScope
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.SnackbarDuration
import androidx.compose.material3.SnackbarHost
import androidx.compose.material3.SnackbarHostState
import androidx.compose.material3.SnackbarResult
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.saveable.rememberSaveableStateHolder
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.platform.LocalAccessibilityManager
import androidx.compose.ui.platform.LocalResources
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.DpSize
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import io.github.varitras.denoncontrol.R
import io.github.varitras.denoncontrol.core.ReceiverView
import io.github.varitras.denoncontrol.music.MusicModel
import io.github.varitras.denoncontrol.music.MusicState
import io.github.varitras.denoncontrol.receiver.AppState
import io.github.varitras.denoncontrol.receiver.ConnectionState
import io.github.varitras.denoncontrol.receiver.Notice
import io.github.varitras.denoncontrol.receiver.ReceiverConnection
import io.github.varitras.denoncontrol.receiver.ReceiverControls
import io.github.varitras.denoncontrol.receiver.heading
import io.github.varitras.denoncontrol.tiles.HomeModel
import io.github.varitras.denoncontrol.tiles.HomeSheet
import io.github.varitras.denoncontrol.tiles.HomeState
import io.github.varitras.denoncontrol.tiles.PageId
import io.github.varitras.denoncontrol.tiles.ValueSheet
import io.github.varitras.denoncontrol.ui.home.ArrangeBar
import io.github.varitras.denoncontrol.ui.home.HomeContent
import io.github.varitras.denoncontrol.ui.home.HomeNavigation
import io.github.varitras.denoncontrol.ui.home.HomeScreen
import io.github.varitras.denoncontrol.ui.home.HomeSheets
import io.github.varitras.denoncontrol.ui.home.LocalCoverMotion
import io.github.varitras.denoncontrol.ui.home.PageSwitcher
import io.github.varitras.denoncontrol.ui.home.RunningZone2
import io.github.varitras.denoncontrol.ui.home.TileStore
import io.github.varitras.denoncontrol.ui.home.showsHdmiValues
import io.github.varitras.denoncontrol.ui.more.AboutPage
import io.github.varitras.denoncontrol.ui.more.AppearancePage
import io.github.varitras.denoncontrol.ui.more.DeviceSettings
import io.github.varitras.denoncontrol.ui.more.LicenceList
import io.github.varitras.denoncontrol.ui.more.LicencePage
import io.github.varitras.denoncontrol.ui.more.MoreActions
import io.github.varitras.denoncontrol.ui.more.MorePage
import io.github.varitras.denoncontrol.ui.music.MusicPage
import io.github.varitras.denoncontrol.ui.music.MusicQuestionDialog
import io.github.varitras.denoncontrol.ui.parts.Centred
import io.github.varitras.denoncontrol.ui.parts.ColumnTitle
import io.github.varitras.denoncontrol.ui.parts.LocalPageWidth
import io.github.varitras.denoncontrol.ui.parts.PageTitle
import io.github.varitras.denoncontrol.ui.parts.ScrollingPage
import io.github.varitras.denoncontrol.ui.parts.Tabs
import io.github.varitras.denoncontrol.ui.player.PlayerPage
import io.github.varitras.denoncontrol.ui.player.QueueOpening
import io.github.varitras.denoncontrol.ui.remote.Remote
import io.github.varitras.denoncontrol.ui.remote.RemoteBlock
import io.github.varitras.denoncontrol.ui.remote.RemotePane
import io.github.varitras.denoncontrol.ui.remote.RemoteSheet
import io.github.varitras.denoncontrol.ui.signal.SignalValues
import io.github.varitras.denoncontrol.ui.sound.EqualizerControls
import io.github.varitras.denoncontrol.ui.sound.SoundControls
import io.github.varitras.denoncontrol.ui.sound.SoundTab
import io.github.varitras.denoncontrol.ui.theme.Spacing
import kotlinx.coroutines.withTimeoutOrNull

private const val COMES_MILLISECONDS = 200
private const val GOES_MILLISECONDS = 120
private const val PLAYER_MILLISECONDS = 300
private const val OUTDATED_ALPHA = 0.5f

/** Everything the pages show and can do. */
private class PagesScope(
    val state: AppState,
    val model: ReceiverConnection,
    val home: HomeState,
    val homeModel: HomeModel,
    val music: MusicState,
    val musicModel: MusicModel,
    val navigation: Navigation,
    val status: Status?,
    val system: SystemActions,
    val messages: SnackbarHostState,
    val window: DpSize,
    /** `null` until a receiver has told anything. */
    val content: HomeContent?
) {
    val isStandby get() = state.connection.isUp && content?.view?.main?.power == false

    /** Pages of values have something else in place of them otherwise. */
    val showsValues get() = content != null && !isStandby

    /** Where the connection stands, with what can be done about it; not while everything goes its way. */
    val problem get() = status?.takeIf { it.steps.isNotEmpty() }

    /** There is something for the player to show. */
    val hasTitle get() = showsValues && content?.view?.playing?.heading != null

    fun columns(page: Page): Columns = columnsFor(
        window,
        ColumnConditions(page, showsValues, home.isArranging, navigation.isEqualizerOpen, hasTitle)
    )
}

/** The pages with what is around them; the player above. */
@Composable
fun Pages(
    state: AppState,
    model: ReceiverConnection,
    home: HomeState,
    homeModel: HomeModel,
    musicModel: MusicModel,
    navigation: Navigation,
    status: Status?,
    system: SystemActions,
    window: DpSize
) {
    val messages = remember { SnackbarHostState() }
    Notices(state.notice, messages, model::noticeShown) { model.setPower(true) }
    val content = state.view?.let { homeContent(state, it, model, home, homeModel, navigation) }
    val music by musicModel.state.collectAsStateWithLifecycle()
    val scope =
        PagesScope(
            state, model, home, homeModel, music, musicModel, navigation, status, system, messages, window, content
        )
    val hasTitle = scope.hasTitle
    val shown = when {
        navigation.isPlayerOpen && hasTitle -> OnScreen.Player
        else -> OnScreen.Page
    }
    LaunchedEffect(hasTitle) { if (!hasTitle) navigation.closePlayer() }
    val hasPlayer = shown == OnScreen.Player || scope.columns(navigation.page).side == SideColumn.Player
    LaunchedEffect(hasPlayer) { if (!hasPlayer) navigation.closeQueue() }
    val showsLibrary = shown == OnScreen.Page && navigation.page == Page.Library
    LaunchedEffect(showsLibrary) { if (showsLibrary) musicModel.open() else musicModel.close() }
    if (scope.showsHdmiValues && shown == OnScreen.Page) HdmiValuesOnScreen(model::showHdmiValues)

    LaunchedEffect(scope.hasEqualizer) { if (!scope.hasEqualizer) navigation.closeEqualizer() }
    if (scope.showsEqualizer && shown == OnScreen.Page) EqualizerOnScreen(model::showEqualizer)

    val hasRemote = scope.columns(navigation.page).remote != null
    val sheet = home.sheet.takeUnless { it == HomeSheet.Remote && hasRemote }
    LaunchedEffect(home.sheet, sheet) { if (home.sheet != sheet) homeModel.closeSheet() }

    val motion = Modifier.followingBack(scope.canGoBack, scope::goBack)
    Box(motion) {
        PageOrAbove(scope, shown)
    }
    music.question?.let { MusicQuestionDialog(it, musicModel::answer) }
    when (sheet) {
        null -> Unit

        is ValueSheet -> content?.let { HomeSheets(sheet, it, homeModel::closeSheet) }

        HomeSheet.Remote -> RemoteSheet(
            remoteOf(state, model),
            state.volume,
            volumeActions(model),
            model::allowLoud,
            homeModel::closeSheet
        )
    }
}

private enum class OnScreen { Page, Player }

/** The start page of the signal is to be seen, from which back leads to one of tiles. */
private val PagesScope.showsSignal: Boolean
    get() = showsValues && navigation.page == Page.Start && !navigation.isPlayerOpen && !home.page.id.hasTiles

private val PagesScope.canGoBack: Boolean get() = home.isArranging || navigation.canGoBack || showsSignal

/** Up through the lists of the library before the page is left. */
private fun PagesScope.goBack() {
    val showsLists = showsValues && navigation.page == Page.Library && !navigation.isPlayerOpen
    when {
        home.isArranging -> homeModel.endArranging()
        showsLists && musicModel.back() -> Unit
        showsSignal -> homeModel.back()
        else -> navigation.back()
    }
}

/** The page chosen once more goes to its top. */
private fun PagesScope.choose(page: Page) {
    if (page == Page.Library && navigation.page == page) musicModel.toTop()
    navigation.show(page)
}

@OptIn(ExperimentalSharedTransitionApi::class)
@Composable
private fun PageOrAbove(scope: PagesScope, shown: OnScreen) {
    SharedTransitionLayout {
        val around = rememberSaveableStateHolder()
        AnimatedContent(shown, transitionSpec = { fade(PLAYER_MILLISECONDS, PLAYER_MILLISECONDS) }) { target ->
            CompositionLocalProvider(LocalCoverMotion provides coverMotion(this@SharedTransitionLayout, this)) {
                when (target) {
                    OnScreen.Page -> around.SaveableStateProvider(FRAME) { scope.PageInFrame() }
                    OnScreen.Player -> scope.content?.let { scope.Player(it) }
                }
            }
        }
    }
}

private fun AnimatedContentTransitionScope<*>.fade(comes: Int, goes: Int): ContentTransform =
    fadeIn(tween(comes)) togetherWith fadeOut(tween(goes))

private const val COVER = "cover"
private const val FRAME = "frame"

@OptIn(ExperimentalSharedTransitionApi::class)
private fun coverMotion(
    shared: SharedTransitionScope,
    visibility: AnimatedVisibilityScope
): @Composable () -> Modifier = {
    with(shared) {
        Modifier.sharedElement(
            rememberSharedContentState(COVER),
            visibility,
            boundsTransform = { _, _ -> tween(PLAYER_MILLISECONDS) }
        )
    }
}

private val PagesScope.showsHdmiValues: Boolean
    get() = showsValues && (columns(navigation.page).side == SideColumn.Signal || showsHdmiTiles)

private val PagesScope.showsHdmiTiles: Boolean
    get() = navigation.page == Page.Start &&
        (home.page.id == PageId.Signal || home.page.tiles.any { it.kind.showsHdmiValues })

private val PagesScope.hasEqualizer: Boolean get() = showsValues && content?.view?.equalizer != null

private val PagesScope.showsEqualizer: Boolean
    get() = hasEqualizer && navigation.page == Page.Sound && navigation.isEqualizerOpen

/** Its curves are many, so they are read only while they can be seen. */
@Composable
private fun EqualizerOnScreen(show: (Boolean) -> Unit) = DisposableEffect(show) {
    show(true)
    onDispose { show(false) }
}

/** The receiver tells these only when asked, which is worth it only while they can be seen. */
@Composable
private fun HdmiValuesOnScreen(show: (Boolean) -> Unit) = DisposableEffect(show) {
    show(true)
    onDispose { show(false) }
}

@Composable
private fun PagesScope.Player(content: HomeContent) = Box(Modifier.safeDrawingPadding(), Alignment.TopCenter) {
    PlayerPage(content, navigation::closePlayer, saveStation, queueOpening) { problem?.let { StatusCard(it) } }
    Messages()
}

/** `null` while that or something else is under way. */
private val PagesScope.saveStation: (() -> Unit)? get() = musicModel::saveStation.takeIf { music.task == null }

private val PagesScope.queueOpening: QueueOpening
    get() = QueueOpening(navigation.isQueueOpen, navigation::openQueue, navigation::closeQueue)

/** At the top of a page a message hides neither the volume nor, mostly, what it is about. */
@Composable
private fun PagesScope.Messages() = SnackbarHost(messages, Modifier.widthIn(max = Spacing.pageWidth))

/** Volume and pages around one page. */
@Composable
private fun PagesScope.PageInFrame() {
    val around = if (home.isArranging) {
        Surroundings(pages = null, controls = { TileStore(home, homeModel, it) }, offer = {})
    } else {
        val actions = volumeActions(model)
        Surroundings(
            pages = {
                if (it == FrameShape.Upright) {
                    PageBar(navigation.page, ::choose)
                } else {
                    PageRail(navigation.page, ::choose)
                }
            },
            controls = { shape ->
                FittedTo(columns(navigation.page)) {
                    VolumeFor(
                        shape,
                        { VolumeBar(state.volume, actions, it) },
                        { VolumeColumn(state.volume, actions, it) }
                    )
                }
            },
            offer = {
                FittedTo(columns(navigation.page)) { Centred { LoudOffer(state.volume, model::allowLoud) } }
            }
        )
    }
    Frame(around) { shape ->
        val pages = rememberSaveableStateHolder()
        AnimatedContent(
            navigation.page,
            Modifier.fillMaxSize(),
            transitionSpec = { fade(COMES_MILLISECONDS, GOES_MILLISECONDS) }
        ) { page ->
            pages.SaveableStateProvider(page.name) {
                InColumns(page) {
                    when (page) {
                        Page.Start -> StartPage(shape)
                        Page.Library -> LibraryPage(shape)
                        Page.Sound -> SoundPage(shape)
                        Page.More -> More()
                    }
                }
            }
        }
        Messages()
    }
}

/** As wide as the [columns]; a single one stays in the middle. */
@Composable
private fun FittedTo(columns: Columns, content: @Composable () -> Unit) {
    val width = if (columns == Columns.Single) Spacing.pageWidth else Dp.Infinity
    CompositionLocalProvider(LocalPageWidth provides width, content = content)
}

private val REMOTE_BELOW_TILES_HEIGHT = 340.dp

/** Of the signal beside it. */
private const val REMOTE_WIDTH = 0.8f
private val LOWEST_REMOTE = 240.dp
private val HIGHEST_REMOTE = 480.dp

/** The page that [show] draws keeps its place in the composition, with room beside it or without. */
@Composable
private fun PagesScope.InColumns(page: Page, show: @Composable () -> Unit) {
    val columns = columns(page)
    FittedTo(columns) {
        Row(Modifier.fillMaxSize()) {
            Column(Modifier.weight(columns.page)) {
                Box(Modifier.weight(1f)) { show() }
                if (columns.remote == RemotePlace.BelowTiles && content != null) {
                    val place = Modifier
                        .padding(horizontal = Spacing.page)
                        .padding(top = Spacing.gap)
                        .height(REMOTE_BELOW_TILES_HEIGHT)
                    RemotePane(content.remote, place)
                }
            }
            if (columns.side != null && content != null) {
                Box(Modifier.weight(1f)) { Side(columns.side, page, content) }
            }
            if (columns.remote == RemotePlace.Beside && content != null) {
                RemoteColumn(content.remote, Modifier.weight(REMOTE_WIDTH))
            }
        }
    }
}

@Composable
private fun PagesScope.Side(column: SideColumn, page: Page, content: HomeContent) = when (column) {
    SideColumn.Signal -> Values(content, header = { SignalTitle(page) }, saysProblem = false) {
        SignalValues(content, state.volume)
    }

    // The cover goes its way from a tile to the player over the whole screen only.
    SideColumn.Player -> CompositionLocalProvider(LocalCoverMotion provides { Modifier }) {
        PlayerPage(content, close = null, saveStation, queueOpening) {}
    }
}

/** Like the title of the page it stands beside. */
@Composable
private fun SignalTitle(page: Page) {
    val title = stringResource(R.string.signal)
    if (page == Page.Start) ColumnTitle(title) else PageTitle(title)
}

@Composable
private fun RemoteColumn(remote: Remote, modifier: Modifier) = Column(modifier.padding(end = Spacing.page)) {
    ColumnTitle(stringResource(R.string.remote))
    BoxWithConstraints(Modifier.weight(1f)) {
        val height = maxHeight.coerceIn(LOWEST_REMOTE, HIGHEST_REMOTE)
        Box(Modifier.verticalScroll(rememberScrollState())) { RemotePane(remote, Modifier.height(height)) }
    }
}

@Composable
private fun PagesScope.StartPage(shape: FrameShape) = Column {
    // The tiles can be arranged although the receiver is off.
    val showsTiles = content != null && (!isStandby || home.isArranging)
    val isLow = shape == FrameShape.Low
    val hasRemoteBeside = columns(Page.Start).remote != null
    val openRemote = { homeModel.openSheet(HomeSheet.Remote) }.takeUnless { hasRemoteBeside }
    Centred {
        when {
            home.isArranging -> ArrangeBar(home, homeModel)
            isLow && showsTiles -> TopBar(state, model, openRemote) { PageSwitcher(home, homeModel, it) }
            else -> TopBar(state, model, openRemote)
        }
    }
    if (content == null || !showsTiles) return@Column Instead()
    if (!isLow) Centred { PageSwitcher(home, homeModel, Modifier.padding(horizontal = Spacing.page)) }
    Centred {
        val signal = @Composable { Values(content, header = {}) { SignalValues(content, state.volume) } }
        HomeScreen(home, homeModel, content, hasRemoteBeside, signal) {
            problem?.let { StatusCard(it, Modifier.padding(bottom = Spacing.gap)) }
        }
    }
}

/** What stands in place of values: why there are none, or that the receiver is off. */
@Composable
private fun PagesScope.Instead() {
    if (content == null) return status?.let { StatusPage(it) } ?: Unit
    StatusPage(standbyStatus { model.setPower(true) }) {
        if (content.view.zone2?.power == true) RunningZone2(content)
    }
}

@Composable
private fun PagesScope.LibraryPage(shape: FrameShape) {
    if (!showsValues) return WithoutValues(R.string.library)
    val isLow = shape == FrameShape.Low
    MusicPage(
        music,
        musicModel,
        ::goBack,
        hasTabsBeside = isLow,
        progress = { ConnectionProgress(hasRoom = !isLow) }
    ) { problem?.let { StatusCard(it) } }
}

@Composable
private fun PagesScope.ConnectionProgress(hasRoom: Boolean) {
    val progress = progressText(state.connection) ?: return
    if (content != null) Progress(stringResource(progress), hasRoom)
}

@Composable
private fun PagesScope.Title(title: Int) = PageTitle(stringResource(title)) { ConnectionProgress(hasRoom = true) }

@Composable
private fun PagesScope.WithoutValues(title: Int) = Column {
    Centred { Title(title) }
    Instead()
}

@Composable
private fun PagesScope.SoundPage(shape: FrameShape) {
    if (content == null || isStandby) return WithoutValues(R.string.nav_sound)
    val tab = navigation.soundTab
    // Each has its own place it was scrolled to.
    val parts = rememberSaveableStateHolder()
    if (showsEqualizer) {
        return parts.SaveableStateProvider(EQUALIZER) {
            Values(content, header = { EqualizerHeader() }) { EqualizerControls(content) }
        }
    }
    parts.SaveableStateProvider(tab) {
        Values(content, header = { SoundHeader(tab, isLow = shape == FrameShape.Low) }) {
            SoundControls(tab, content, navigation::openEqualizer)
        }
    }
}

private const val EQUALIZER = "equalizer"

@Composable
private fun PagesScope.EqualizerHeader() = PageTitle(stringResource(R.string.graphic_eq), navigation::back) {
    ConnectionProgress(hasRoom = true)
}

private val TABS_BESIDE_TITLE = 300.dp

/** As on the page of the library: where the page is low, the tabs stand beside the title. */
@Composable
private fun PagesScope.SoundHeader(tab: SoundTab, isLow: Boolean) {
    val names = SoundTab.entries.map { stringResource(it.label) }
    val tabs = @Composable { modifier: Modifier ->
        Tabs(names, tab.ordinal, modifier) { navigation.show(SoundTab.entries[it]) }
    }
    if (isLow) {
        return PageTitle(stringResource(R.string.nav_sound)) {
            // In line with the rows below.
            tabs(Modifier.padding(end = Spacing.gap).width(TABS_BESIDE_TITLE))
            ConnectionProgress(hasRoom = false)
        }
    }
    Title(R.string.nav_sound)
    tabs(Modifier.padding(horizontal = Spacing.page).padding(bottom = Spacing.gap))
}

/** Where the connection stands is said once, so not where [saysProblem] leaves it to the page beside. */
@Composable
private fun PagesScope.Values(
    content: HomeContent,
    header: @Composable () -> Unit,
    saysProblem: Boolean = true,
    show: @Composable () -> Unit
) = ScrollingPage(header) {
    if (saysProblem) problem?.let { StatusCard(it) }
    Column(
        Modifier.alpha(if (content.isCurrent) 1f else OUTDATED_ALPHA),
        Arrangement.spacedBy(Spacing.gap)
    ) { show() }
}

private fun PagesScope.deviceSettings(content: HomeContent): DeviceSettings {
    val problem = progressText(state.connection) ?: R.string.not_connected
    return DeviceSettings(
        content.view.settings,
        content.isCurrent,
        problem.takeUnless { content.isCurrent },
        content.controls
    )
}

@Composable
private fun PagesScope.More() {
    var isChoosing by rememberSaveable { mutableStateOf(false) }
    val parts = rememberSaveableStateHolder()
    val part = navigation.morePart
    parts.SaveableStateProvider(part) {
        when (part) {
            MorePart.Overview -> MorePage(
                home.pages.ofTiles,
                state.isOnLockScreen,
                state.volumeKeys,
                content?.let { deviceSettings(it) },
                MoreActions(
                    arrange = content?.let {
                        { id ->
                            homeModel.arrangePage(id)
                            navigation.show(Page.Start)
                        }
                    },
                    openAppearance = { navigation.show(MorePart.Appearance) },
                    openReceivers = { isChoosing = true },
                    setOnLockScreen = model::setOnLockScreen,
                    setVolumeKeys = model::setVolumeKeys,
                    openAbout = { navigation.show(MorePart.About) }
                )
            )

            MorePart.Appearance -> home.settings?.let {
                AppearancePage(it, homeModel, system.openLanguageSettings, navigation::back)
            }

            MorePart.About -> AboutPage(
                system.openLink,
                openLicences = {
                    navigation.show(
                        if (it == LicenceList.Rust) MorePart.RustLicences else MorePart.KotlinLicences
                    )
                },
                navigation::back
            )

            MorePart.KotlinLicences -> LicencePage(LicenceList.Kotlin, navigation::back)

            MorePart.RustLicences -> LicencePage(LicenceList.Rust, navigation::back)
        }
    }
    if (isChoosing) Receivers(state, model) { isChoosing = false }
}

private fun remoteOf(state: AppState, controls: ReceiverControls): Remote {
    val view = state.view
    val isConnected = state.connection == ConnectionState.Connected
    return Remote(RemoteBlock.of(isConnected, view?.main?.power), view?.menuOpen == true, controls)
}

@Composable
private fun homeContent(
    state: AppState,
    view: ReceiverView,
    model: ReceiverConnection,
    home: HomeState,
    homeModel: HomeModel,
    navigation: Navigation
): HomeContent {
    val leadsTo = remember(navigation, homeModel, home.isSignalBeside) {
        HomeNavigation(
            openSignal = { homeModel.turnTo(PageId.Signal) }.takeUnless { home.isSignalBeside },
            openPlayer = navigation::openPlayer,
            openLibrary = navigation::openLibrary
        )
    }
    // No tile shows the main zone's volume, and without it a finger on the slider does not have all
    // of them drawn anew.
    val shown = view.copy(main = view.main.copy(volume = null, muted = null))
    val isCurrent = state.connection == ConnectionState.Connected
    val isPlayingOld = state.isPlayingOld
    val takesSource = state.connection.isUp && view.main.takesCommands
    val knowsSource = state.source != null
    val told = listOf(state.viewAt.takeIf { view.playing != null }, isCurrent, isPlayingOld, takesSource, knowsSource)
    return remember(shown, told, state.queue, state.jump, home, model) {
        HomeContent(
            view = shown,
            viewAt = state.viewAt,
            minimumVolume = state.volume.minimum,
            quietVolume = state.volume.quiet,
            recentSources = home.recentSources,
            cover = home.cover,
            offered = home.offered,
            isCurrent = isCurrent,
            isPlayingOld = isPlayingOld,
            knowsSource = knowsSource,
            takesSource = takesSource,
            controls = model,
            remote = remoteOf(state, model),
            navigation = leadsTo,
            queue = state.queue,
            jump = state.jump,
            open = homeModel::openSheet
        )
    }
}

/** Milliseconds the way back stays on the screen; longer for those who asked Android for more time. */
private const val ON_AGAIN = 5_000L

@Composable
private fun Notices(notice: Notice?, messages: SnackbarHostState, shown: (Notice) -> Unit, switchOnAgain: () -> Unit) {
    val resources = LocalResources.current
    val accessibility = LocalAccessibilityManager.current
    LaunchedEffect(notice) {
        if (notice == null) return@LaunchedEffect
        val text = noticeText(resources, notice)
        if (notice != Notice.SwitchedOff) {
            text?.let { messages.showSnackbar(it) }
            return@LaunchedEffect shown(notice)
        }
        val time = accessibility?.calculateRecommendedTimeoutMillis(
            ON_AGAIN,
            containsText = true,
            containsControls = true
        )
        val answer = withTimeoutOrNull(time ?: ON_AGAIN) {
            val again = resources.getString(R.string.switch_on_again)
            messages.showSnackbar(text.orEmpty(), again, duration = SnackbarDuration.Indefinite)
        }
        shown(notice)
        if (answer == SnackbarResult.ActionPerformed) switchOnAgain()
    }
}
