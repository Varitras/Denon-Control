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
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.WindowInsetsSides
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.only
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawing
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.ArrowDropDown
import androidx.compose.material.icons.rounded.PowerSettingsNew
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.IconButtonDefaults
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.NavigationBar
import androidx.compose.material3.NavigationBarItem
import androidx.compose.material3.Scaffold
import androidx.compose.material3.SnackbarDuration
import androidx.compose.material3.SnackbarHost
import androidx.compose.material3.SnackbarHostState
import androidx.compose.material3.SnackbarResult
import androidx.compose.material3.Text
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
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.LocalAccessibilityManager
import androidx.compose.ui.platform.LocalResources
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import io.github.varitras.denoncontrol.R
import io.github.varitras.denoncontrol.core.ReceiverView
import io.github.varitras.denoncontrol.receiver.AppState
import io.github.varitras.denoncontrol.receiver.ConnectionModel
import io.github.varitras.denoncontrol.receiver.ConnectionState
import io.github.varitras.denoncontrol.receiver.Notice
import io.github.varitras.denoncontrol.tiles.HomeModel
import io.github.varitras.denoncontrol.tiles.HomeState
import io.github.varitras.denoncontrol.ui.home.ArrangeBar
import io.github.varitras.denoncontrol.ui.home.HomeContent
import io.github.varitras.denoncontrol.ui.home.HomeNavigation
import io.github.varitras.denoncontrol.ui.home.HomeScreen
import io.github.varitras.denoncontrol.ui.home.HomeSheets
import io.github.varitras.denoncontrol.ui.home.LocalCoverMotion
import io.github.varitras.denoncontrol.ui.home.RunningZone2
import io.github.varitras.denoncontrol.ui.home.TileStore
import io.github.varitras.denoncontrol.ui.home.heading
import io.github.varitras.denoncontrol.ui.home.showsHdmiValues
import io.github.varitras.denoncontrol.ui.more.AboutPage
import io.github.varitras.denoncontrol.ui.more.AppearancePage
import io.github.varitras.denoncontrol.ui.more.LicenceList
import io.github.varitras.denoncontrol.ui.more.LicencePage
import io.github.varitras.denoncontrol.ui.more.MoreActions
import io.github.varitras.denoncontrol.ui.more.MorePage
import io.github.varitras.denoncontrol.ui.parts.Centred
import io.github.varitras.denoncontrol.ui.parts.PageTitle
import io.github.varitras.denoncontrol.ui.parts.ScrollingPage
import io.github.varitras.denoncontrol.ui.player.PlayerPage
import io.github.varitras.denoncontrol.ui.signal.SignalValues
import io.github.varitras.denoncontrol.ui.sound.SoundControls
import io.github.varitras.denoncontrol.ui.theme.Shapes
import io.github.varitras.denoncontrol.ui.theme.Sizes
import io.github.varitras.denoncontrol.ui.theme.Spacing
import kotlinx.coroutines.withTimeoutOrNull

private const val COMES_MILLISECONDS = 200
private const val GOES_MILLISECONDS = 120
private const val PLAYER_MILLISECONDS = 300
private const val OUTDATED_ALPHA = 0.5f

/** Everything the pages show and can do. */
private class PagesScope(
    val state: AppState,
    val model: ConnectionModel,
    val home: HomeState,
    val homeModel: HomeModel,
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

/** The pages with what is around them, and the player above. */
@OptIn(ExperimentalSharedTransitionApi::class)
@Composable
fun Pages(
    state: AppState,
    model: ConnectionModel,
    home: HomeState,
    homeModel: HomeModel,
    navigation: Navigation,
    status: Status?,
    system: SystemActions
) {
    val messages = remember { SnackbarHostState() }
    Notices(state.notice, messages, model::noticeShown) { model.setPower(true) }
    val content = state.view?.let { homeContent(state, it, model, home, homeModel, navigation) }
    val scope = PagesScope(state, model, home, homeModel, navigation, status, system, messages, content)
    val hasTitle = content?.view?.playing?.heading != null && !scope.isStandby
    val showsPlayer = navigation.isPlayerOpen && hasTitle
    LaunchedEffect(hasTitle) { if (!hasTitle) navigation.closePlayer() }
    if (scope.showsHdmiValues && !showsPlayer) HdmiValuesOnScreen(model::showHdmiValues)

    val motion = Modifier.followingBack(home.isArranging || navigation.canGoBack) {
        if (home.isArranging) homeModel.endArranging() else navigation.back()
    }
    SharedTransitionLayout(motion) {
        val around = rememberSaveableStateHolder()
        AnimatedContent(showsPlayer, transitionSpec = { fade(PLAYER_MILLISECONDS, PLAYER_MILLISECONDS) }) { isPlayer ->
            CompositionLocalProvider(LocalCoverMotion provides coverMotion(this@SharedTransitionLayout, this)) {
                if (isPlayer) {
                    content?.let { scope.Player(it) }
                } else {
                    around.SaveableStateProvider(FRAME) { scope.Frame() }
                }
            }
        }
    }
    content?.let { HomeSheets(home.sheet, it, homeModel::closeSheet) }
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
    PlayerPage(content, navigation::closePlayer) { problem?.let { StatusCard(it) } }
    SnackbarHost(messages, Modifier.align(Alignment.BottomCenter))
}

/** Volume and pages below, one page above. */
@Composable
private fun PagesScope.Frame() {
    val aside = Modifier.windowInsetsPadding(WindowInsets.safeDrawing.only(WindowInsetsSides.Horizontal))
    Scaffold(
        bottomBar = {
            if (home.isArranging) {
                TileStore(home, homeModel, aside.navigationBarsPadding())
                return@Scaffold
            }
            Column {
                Centred(aside) {
                    VolumeBar(state.volume, volumeActions(model), Modifier.padding(Spacing.page, Spacing.gap))
                }
                PageBar(navigation.page, navigation::show)
            }
        },
        snackbarHost = { SnackbarHost(messages) },
        contentWindowInsets = WindowInsets.safeDrawing.only(WindowInsetsSides.Horizontal + WindowInsetsSides.Top)
    ) { padding ->
        val pages = rememberSaveableStateHolder()
        AnimatedContent(
            navigation.page,
            Modifier.fillMaxSize().padding(padding),
            transitionSpec = { fade(COMES_MILLISECONDS, GOES_MILLISECONDS) }
        ) { page ->
            pages.SaveableStateProvider(page) {
                when (page) {
                    Page.Start -> StartPage()
                    Page.Signal -> ValuePage(R.string.signal) { SignalValues(it, state.volume) }
                    Page.Sound -> ValuePage(R.string.nav_sound) { SoundControls(it) }
                    Page.More -> More()
                }
            }
        }
    }
}

@Composable
private fun volumeActions(model: ConnectionModel) = remember(model) {
    VolumeActions(
        startDrag = model::startVolumeDrag,
        drag = model::dragVolume,
        endDrag = model::endVolumeDrag,
        set = model::setVolume,
        setMuted = model::setMuted,
        allowLoud = model::allowLoud
    )
}

@Composable
private fun PagesScope.StartPage() = Column {
    Centred { if (home.isArranging) ArrangeBar(home, homeModel) else TopBar(state, model) }
    // The tiles can be arranged although the receiver is off.
    if (content == null || (isStandby && !home.isArranging)) return@Column Instead()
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
    val header = @Composable { PageTitle(stringResource(title)) { Progress(state) } }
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
                MoreActions(
                    arrange = content?.let {
                        { id ->
                            homeModel.arrangePage(id)
                            navigation.show(Page.Start)
                        }
                    },
                    openAppearance = { navigation.show(MorePart.Appearance) },
                    openReceivers = { isChoosing = true },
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

@Composable
private fun homeContent(
    state: AppState,
    view: ReceiverView,
    model: ConnectionModel,
    home: HomeState,
    homeModel: HomeModel,
    navigation: Navigation
): HomeContent {
    val leadsTo = remember(navigation) {
        HomeNavigation(openSignal = { navigation.show(Page.Signal) }, openPlayer = navigation::openPlayer)
    }
    // No tile shows the main zone's volume, and without it a finger on the slider does not have all
    // of them drawn anew.
    val shown = view.copy(main = view.main.copy(volume = null, muted = null))
    val isCurrent = state.connection == ConnectionState.Connected
    val takesSource = state.connection.isUp && view.main.takesCommands
    return remember(shown, state.viewAt.takeIf { view.playing != null }, home, isCurrent, takesSource, model) {
        HomeContent(
            view = shown,
            viewAt = state.viewAt,
            minimumVolume = state.volume.minimum,
            quietVolume = state.volume.quiet,
            recentSources = home.recentSources,
            cover = home.cover,
            offered = home.offered,
            isCurrent = isCurrent,
            takesSource = takesSource,
            controls = model,
            navigation = leadsTo,
            open = homeModel::openSheet
        )
    }
}

@Composable
private fun Receivers(state: AppState, model: ConnectionModel, close: () -> Unit) {
    val actions = ReceiversActions(model::choose, model::openSetup, model::rename, model::remove)
    ReceiversSheet(state.devices, state.receiver, actions, close)
}

@Composable
private fun TopBar(state: AppState, model: ConnectionModel) {
    var isChoosing by rememberSaveable { mutableStateOf(false) }
    Row(Modifier.fillMaxWidth().padding(Spacing.gap), verticalAlignment = Alignment.CenterVertically) {
        Box(Modifier.weight(1f)) { ReceiverName(state.receiver.orEmpty()) { isChoosing = true } }
        Progress(state)
        PowerButton(state, model::setPower)
    }
    if (isChoosing) Receivers(state, model) { isChoosing = false }
}

@Composable
private fun ReceiverName(name: String, open: () -> Unit) = Row(
    Modifier
        .clip(Shapes.button)
        .clickable(onClickLabel = stringResource(R.string.receivers_switch), role = Role.Button, onClick = open)
        .heightIn(min = Sizes.touch)
        .padding(horizontal = Spacing.gap),
    verticalAlignment = Alignment.CenterVertically
) {
    Text(
        name,
        Modifier.weight(1f, fill = false).semantics { heading() },
        style = MaterialTheme.typography.titleLarge,
        maxLines = 1,
        overflow = TextOverflow.Ellipsis
    )
    Icon(Icons.Rounded.ArrowDropDown, null, tint = MaterialTheme.colorScheme.onSurfaceVariant)
}

/** Passes by itself, so it takes no place from the values that are there already. */
@Composable
private fun Progress(state: AppState) {
    val text = when (state.connection) {
        ConnectionState.Connecting -> R.string.connecting
        ConnectionState.Reading -> R.string.updating
        else -> return
    }
    if (state.view == null) return
    Text(
        stringResource(text),
        Modifier.padding(horizontal = Spacing.gap),
        style = MaterialTheme.typography.bodyMedium,
        color = MaterialTheme.colorScheme.onSurfaceVariant
    )
}

@Composable
private fun PowerButton(state: AppState, setPower: (Boolean) -> Unit) {
    val main = state.view?.main
    val isOn = main?.power == true
    val colours = MaterialTheme.colorScheme
    IconButton(
        { setPower(!isOn) },
        enabled = state.connection.isUp && main?.takesCommands == true && main.power != null,
        colors = IconButtonDefaults.iconButtonColors(contentColor = if (isOn) colours.primary else colours.outline)
    ) {
        val label = if (isOn) R.string.switch_off else R.string.switch_on
        Icon(Icons.Rounded.PowerSettingsNew, stringResource(label))
    }
}

@Composable
private fun PageBar(current: Page, choose: (Page) -> Unit) = NavigationBar(
    containerColor = MaterialTheme.colorScheme.surfaceContainer
) {
    Page.entries.forEach { page ->
        NavigationBarItem(
            page == current,
            { choose(page) },
            { Icon(page.icon, null) },
            label = { Text(stringResource(page.label)) }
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
