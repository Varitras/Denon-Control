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
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.foundation.layout.widthIn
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
import io.github.varitras.denoncontrol.ui.more.LicenceList
import io.github.varitras.denoncontrol.ui.more.LicencePage
import io.github.varitras.denoncontrol.ui.more.MoreActions
import io.github.varitras.denoncontrol.ui.more.MorePage
import io.github.varitras.denoncontrol.ui.music.MusicPage
import io.github.varitras.denoncontrol.ui.parts.Centred
import io.github.varitras.denoncontrol.ui.parts.PageTitle
import io.github.varitras.denoncontrol.ui.parts.ScrollingPage
import io.github.varitras.denoncontrol.ui.player.PlayerPage
import io.github.varitras.denoncontrol.ui.remote.Remote
import io.github.varitras.denoncontrol.ui.remote.RemoteBlock
import io.github.varitras.denoncontrol.ui.remote.RemoteSheet
import io.github.varitras.denoncontrol.ui.signal.SignalValues
import io.github.varitras.denoncontrol.ui.sound.SoundControls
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
    /** `null` until a receiver has told anything. */
    val content: HomeContent?
) {
    val isStandby get() = state.connection.isUp && content?.view?.main?.power == false

    /** Where the connection stands, with what can be done about it; not while everything goes its way. */
    val problem get() = status?.takeIf { it.steps.isNotEmpty() }
}

/** The pages with what is around them; the player and the music above. */
@Composable
fun Pages(
    state: AppState,
    model: ReceiverConnection,
    home: HomeState,
    homeModel: HomeModel,
    musicModel: MusicModel,
    navigation: Navigation,
    status: Status?,
    system: SystemActions
) {
    val messages = remember { SnackbarHostState() }
    Notices(state.notice, messages, model::noticeShown) { model.setPower(true) }
    val content = state.view?.let { homeContent(state, it, model, home, homeModel, navigation) }
    val music by musicModel.state.collectAsStateWithLifecycle()
    val scope =
        PagesScope(state, model, home, homeModel, music, musicModel, navigation, status, system, messages, content)
    val hasTitle = content?.view?.playing?.heading != null && !scope.isStandby
    val shown = when {
        navigation.isMusicOpen -> OnScreen.Music
        navigation.isPlayerOpen && hasTitle -> OnScreen.Player
        else -> OnScreen.Page
    }
    LaunchedEffect(hasTitle) { if (!hasTitle) navigation.closePlayer() }
    LaunchedEffect(navigation.isMusicOpen) { if (navigation.isMusicOpen) musicModel.open() else musicModel.close() }
    MusicOfOneReceiver(state.receiver, navigation::closeMusic)
    if (scope.showsHdmiValues && shown == OnScreen.Page) HdmiValuesOnScreen(model::showHdmiValues)

    val motion = Modifier.followingBack(home.isArranging || navigation.canGoBack) {
        if (home.isArranging) homeModel.endArranging() else scope.goBack()
    }
    Box(motion) {
        PageOrAbove(scope, shown)
    }
    when (val sheet = home.sheet) {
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

private enum class OnScreen { Page, Player, Music }

/** Up through the lists of the music before anything closes. */
private fun PagesScope.goBack() {
    if (navigation.isMusicOpen && musicModel.back()) return
    navigation.back()
}

/** Closes the music when another receiver takes the place of the one it belongs to. */
@Composable
internal fun MusicOfOneReceiver(receiver: String?, close: () -> Unit) {
    var known by rememberSaveable { mutableStateOf(receiver) }
    LaunchedEffect(receiver) {
        // Right after the start the name is not read yet.
        if (receiver == null) return@LaunchedEffect
        if (known != null && known != receiver) close()
        known = receiver
    }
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
                    OnScreen.Music -> scope.Music()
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
    get() = content != null && !isStandby && when (navigation.page) {
        Page.Start -> home.page.tiles.any { it.kind.showsHdmiValues }
        Page.Signal -> true
        Page.Sound, Page.More -> false
    }

/** The receiver tells these only when asked, which is worth it only while they can be seen. */
@Composable
private fun HdmiValuesOnScreen(show: (Boolean) -> Unit) = DisposableEffect(show) {
    show(true)
    onDispose { show(false) }
}

@Composable
private fun PagesScope.Player(content: HomeContent) = Box(Modifier.safeDrawingPadding(), Alignment.TopCenter) {
    val saveStation = musicModel::saveStation.takeIf { music.task == null }
    PlayerPage(content, navigation::closePlayer, saveStation) { problem?.let { StatusCard(it) } }
    Messages()
}

@Composable
private fun PagesScope.Music() = Box(Modifier.safeDrawingPadding(), Alignment.BottomCenter) {
    val switchOn = { model.setPower(true) }.takeIf { isStandby }
    MusicPage(music, musicModel, ::goBack, switchOn) { problem?.let { StatusCard(it) } }
    Messages()
}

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
                    PageBar(navigation.page, navigation::show)
                } else {
                    PageRail(navigation.page, navigation::show)
                }
            },
            controls = { shape ->
                VolumeFor(shape, { VolumeBar(state.volume, actions, it) }, { VolumeColumn(state.volume, actions, it) })
            },
            offer = { Centred { LoudOffer(state.volume, model::allowLoud) } }
        )
    }
    Frame(around) { shape ->
        val pages = rememberSaveableStateHolder()
        AnimatedContent(
            navigation.page,
            Modifier.fillMaxSize(),
            transitionSpec = { fade(COMES_MILLISECONDS, GOES_MILLISECONDS) }
        ) { page ->
            pages.SaveableStateProvider(page) {
                when (page) {
                    Page.Start -> StartPage(shape)
                    Page.Signal -> ValuePage(R.string.signal) { SignalValues(it, state.volume) }
                    Page.Sound -> ValuePage(R.string.nav_sound) { SoundControls(it) }
                    Page.More -> More()
                }
            }
        }
        Messages()
    }
}

@Composable
private fun volumeActions(model: ReceiverConnection) = remember(model) {
    VolumeActions(
        startDrag = model::startVolumeDrag,
        drag = model::dragVolume,
        endDrag = model::endVolumeDrag,
        set = model::setVolume,
        setMuted = model::setMuted
    )
}

@Composable
private fun PagesScope.StartPage(shape: FrameShape) = Column {
    // The tiles can be arranged although the receiver is off.
    val showsTiles = content != null && (!isStandby || home.isArranging)
    val isLow = shape == FrameShape.Low
    val openRemote = { homeModel.openSheet(HomeSheet.Remote) }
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
        HomeScreen(home, homeModel, content) {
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

/** A page of values and controls, all of them greyed while they are not those of now. */
@Composable
private fun PagesScope.ValuePage(title: Int, show: @Composable (HomeContent) -> Unit) {
    val progress = progressText(state.connection).takeIf { content != null }
    val header = @Composable {
        PageTitle(stringResource(title)) { progress?.let { Progress(stringResource(it), hasRoom = true) } }
    }
    if (content == null || isStandby) {
        return Column {
            Centred { header() }
            Instead()
        }
    }
    ScrollingPage(header) {
        problem?.let { StatusCard(it) }
        Column(
            Modifier.alpha(if (content.isCurrent) 1f else OUTDATED_ALPHA),
            Arrangement.spacedBy(Spacing.gap)
        ) { show(content) }
    }
}

@Composable
private fun PagesScope.More() {
    var isChoosing by rememberSaveable { mutableStateOf(false) }
    val parts = rememberSaveableStateHolder()
    val part = navigation.morePart
    parts.SaveableStateProvider(part) {
        when (part) {
            MorePart.Overview -> MorePage(
                home.pages.pages,
                state.isOnLockScreen,
                MoreActions(
                    openMusic = navigation::openMusic.takeIf { content != null },
                    arrange = content?.let {
                        { id ->
                            homeModel.arrangePage(id)
                            navigation.show(Page.Start)
                        }
                    },
                    openAppearance = { navigation.show(MorePart.Appearance) },
                    openReceivers = { isChoosing = true },
                    setOnLockScreen = model::setOnLockScreen,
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
    val leadsTo = remember(navigation) {
        HomeNavigation(
            openSignal = { navigation.show(Page.Signal) },
            openPlayer = navigation::openPlayer,
            openMusic = navigation::openMusic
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
    return remember(shown, told, home, model) {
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
