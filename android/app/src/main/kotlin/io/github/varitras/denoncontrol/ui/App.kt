package io.github.varitras.denoncontrol.ui

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.clickable
import androidx.compose.foundation.isSystemInDarkTheme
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
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.ArrowDropDown
import androidx.compose.material.icons.rounded.PowerSettingsNew
import androidx.compose.material.icons.rounded.SettingsRemote
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.IconButtonDefaults
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.NavigationBar
import androidx.compose.material3.NavigationBarItem
import androidx.compose.material3.Scaffold
import androidx.compose.material3.SnackbarHost
import androidx.compose.material3.SnackbarHostState
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.vector.ImageVector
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
import io.github.varitras.denoncontrol.tiles.PageId
import io.github.varitras.denoncontrol.ui.home.ArrangeBar
import io.github.varitras.denoncontrol.ui.home.HomeContent
import io.github.varitras.denoncontrol.ui.home.HomeNavigation
import io.github.varitras.denoncontrol.ui.home.HomeScreen
import io.github.varitras.denoncontrol.ui.home.HomeSheets
import io.github.varitras.denoncontrol.ui.home.TileStore
import io.github.varitras.denoncontrol.ui.theme.DenonControlTheme
import io.github.varitras.denoncontrol.ui.theme.Shapes
import io.github.varitras.denoncontrol.ui.theme.Sizes
import io.github.varitras.denoncontrol.ui.theme.Spacing
import io.github.varitras.denoncontrol.ui.theme.accentOf

private enum class Page(val icon: ImageVector, val label: Int) {
    Start(Icons.Rounded.SettingsRemote, R.string.nav_start)
}

@Composable
fun App(state: AppState, model: ConnectionModel, home: HomeState, homeModel: HomeModel, system: SystemActions) {
    val connectionActions = remember(model) {
        ConnectionActions(reconnect = model::reconnect, search = model::openSetup, resetDevices = model::resetDevices)
    }
    val status = statusOf(state.connection, connectionActions, system)
    when (state.connection) {
        ConnectionState.Starting -> Box(Modifier.fillMaxSize())

        is ConnectionState.PermissionMissing, is ConnectionState.DevicesUnreadable ->
            status?.let { StatusPage(it, Modifier.safeDrawingPadding()) }

        ConnectionState.NoReceiver -> Setup(state, model, system, close = null)

        else -> when {
            state.isAdding -> Setup(state, model, system, model::closeSetup)
            home.settings == null -> Box(Modifier.fillMaxSize())
            else -> CoverColours(home) { Frame(state, model, home, homeModel, status) }
        }
    }
}

@Composable
private fun Setup(state: AppState, model: ConnectionModel, system: SystemActions, close: (() -> Unit)?) = SetupPage(
    state.setup,
    state.hasNetwork,
    SetupActions(
        search = model::search,
        add = model::add,
        checkAddress = model::checkAddress,
        openWifiSettings = system.openWifiSettings,
        close = close
    )
)

/** On the music page the accent comes from the cover, if it can be read on it. */
@Composable
private fun CoverColours(home: HomeState, content: @Composable () -> Unit) {
    val isDark = isSystemInDarkTheme()
    val isWanted = home.settings?.takesCoverColour == true && home.page.id == PageId.Music
    val hue = home.cover?.hue?.takeIf { isWanted }
    val accent = remember(hue, isDark) { hue?.let { accentOf(it, isDark) } }
    DenonControlTheme(isDark, accent, content)
}

/** Name and power above, volume and pages below, one page between. */
@Composable
private fun Frame(state: AppState, model: ConnectionModel, home: HomeState, homeModel: HomeModel, status: Status?) {
    var page by rememberSaveable { mutableStateOf(Page.Start) }
    val messages = remember { SnackbarHostState() }
    Notices(state.notice, messages, model::noticeShown)
    BackHandler(home.isArranging, homeModel::endArranging)
    val aside = Modifier.windowInsetsPadding(WindowInsets.safeDrawing.only(WindowInsetsSides.Horizontal))
    Scaffold(
        topBar = {
            if (home.isArranging) {
                Centred(Modifier.windowInsetsPadding(TopInsets)) { ArrangeBar(home, homeModel) }
            } else {
                TopBar(state, model)
            }
        },
        bottomBar = {
            if (home.isArranging) {
                TileStore(home, homeModel, aside.navigationBarsPadding())
                return@Scaffold
            }
            Column {
                Centred(aside) {
                    VolumeBar(state.volume, volumeActions(model), Modifier.padding(Spacing.page, Spacing.gap))
                }
                Pages(page) { page = it }
            }
        },
        snackbarHost = { SnackbarHost(messages) },
        contentWindowInsets = TopInsets
    ) { padding ->
        Box(Modifier.padding(padding)) {
            when (page) {
                Page.Start -> Start(state, model, home, homeModel, status)
            }
        }
    }
}

private val TopInsets
    @Composable get() = WindowInsets.safeDrawing.only(WindowInsetsSides.Horizontal + WindowInsetsSides.Top)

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
private fun Start(state: AppState, model: ConnectionModel, home: HomeState, homeModel: HomeModel, status: Status?) {
    val view = state.view
    if (view == null) {
        status?.let { StatusPage(it) }
        return
    }
    if (state.connection.isUp && view.main.power == false) {
        StatusPage(standbyStatus { model.setPower(true) })
        return
    }
    val content = homeContent(state, view, model, home, homeModel)
    Centred {
        HomeScreen(home, homeModel, content, model::showHdmiValues) {
            status?.takeIf { it.steps.isNotEmpty() }?.let {
                StatusCard(it, Modifier.padding(bottom = Spacing.gap))
            }
        }
    }
    HomeSheets(home.sheet, content, homeModel::closeSheet)
}

@Composable
private fun homeContent(
    state: AppState,
    view: ReceiverView,
    model: ConnectionModel,
    home: HomeState,
    homeModel: HomeModel
): HomeContent {
    val navigation = remember { HomeNavigation() }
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
            navigation = navigation,
            open = homeModel::openSheet
        )
    }
}

@Composable
private fun TopBar(state: AppState, model: ConnectionModel) {
    var isChoosing by rememberSaveable { mutableStateOf(false) }
    Centred(Modifier.windowInsetsPadding(TopInsets)) {
        Row(Modifier.fillMaxWidth().padding(Spacing.gap), verticalAlignment = Alignment.CenterVertically) {
            Box(Modifier.weight(1f)) { ReceiverName(state.receiver.orEmpty()) { isChoosing = true } }
            Progress(state)
            PowerButton(state, model::setPower)
        }
    }
    if (isChoosing) {
        val actions = ReceiversActions(model::choose, model::openSetup, model::rename, model::remove)
        ReceiversSheet(state.devices, state.receiver, actions) { isChoosing = false }
    }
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
private fun Pages(current: Page, choose: (Page) -> Unit) = NavigationBar(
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

/** On a wide screen everything stays in one column in the middle. */
@Composable
private fun Centred(modifier: Modifier = Modifier, content: @Composable () -> Unit) =
    Box(modifier.fillMaxWidth(), Alignment.TopCenter) {
        Box(Modifier.widthIn(max = Spacing.pageWidth)) { content() }
    }

@Composable
private fun Notices(notice: Notice?, messages: SnackbarHostState, shown: (Notice) -> Unit) {
    val resources = LocalResources.current
    LaunchedEffect(notice) {
        if (notice == null) return@LaunchedEffect
        noticeText(resources, notice)?.let { messages.showSnackbar(it) }
        shown(notice)
    }
}
