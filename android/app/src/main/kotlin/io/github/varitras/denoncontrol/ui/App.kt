package io.github.varitras.denoncontrol.ui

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
import androidx.compose.foundation.layout.only
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawing
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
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
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.LocalResources
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import io.github.varitras.denoncontrol.R
import io.github.varitras.denoncontrol.receiver.AppState
import io.github.varitras.denoncontrol.receiver.ConnectionModel
import io.github.varitras.denoncontrol.receiver.ConnectionState
import io.github.varitras.denoncontrol.receiver.Notice
import io.github.varitras.denoncontrol.ui.start.StartPage
import io.github.varitras.denoncontrol.ui.theme.Shapes
import io.github.varitras.denoncontrol.ui.theme.Sizes
import io.github.varitras.denoncontrol.ui.theme.Spacing

/** For values that may be those of an earlier connection. */
private const val OUTDATED_ALPHA = 0.5f

private enum class Page(val icon: ImageVector, val label: Int) {
    Start(Icons.Rounded.SettingsRemote, R.string.nav_start)
}

@Composable
fun App(state: AppState, model: ConnectionModel, system: SystemActions) {
    val connectionActions = remember(model) {
        ConnectionActions(reconnect = model::reconnect, search = model::openSetup, resetDevices = model::resetDevices)
    }
    val status = statusOf(state.connection, connectionActions, system)
    when (state.connection) {
        ConnectionState.Starting -> Box(Modifier.fillMaxSize())

        is ConnectionState.PermissionMissing, is ConnectionState.DevicesUnreadable ->
            status?.let { StatusPage(it, Modifier.safeDrawingPadding()) }

        ConnectionState.NoReceiver -> Setup(state, model, system, close = null)

        else -> if (state.isAdding) Setup(state, model, system, model::closeSetup) else Frame(state, model, status)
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

/** Name and power above, volume and pages below, one page between. */
@Composable
private fun Frame(state: AppState, model: ConnectionModel, status: Status?) {
    var page by rememberSaveable { mutableStateOf(Page.Start) }
    val messages = remember { SnackbarHostState() }
    Notices(state.notice, messages, model::noticeShown)
    Scaffold(
        topBar = { TopBar(state, model) },
        bottomBar = {
            Column {
                Centred(Modifier.windowInsetsPadding(WindowInsets.safeDrawing.only(WindowInsetsSides.Horizontal))) {
                    VolumeBar(state.volume, volumeActions(model), Modifier.padding(Spacing.page, Spacing.gap))
                }
                Pages(page) { page = it }
            }
        },
        snackbarHost = { SnackbarHost(messages) },
        contentWindowInsets = WindowInsets.safeDrawing.only(WindowInsetsSides.Horizontal + WindowInsetsSides.Top)
    ) { padding ->
        Box(Modifier.padding(padding)) {
            when (page) {
                Page.Start -> Start(state, model, status)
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
private fun Start(state: AppState, model: ConnectionModel, status: Status?) {
    val view = state.view
    if (view == null) {
        status?.let { StatusPage(it) }
        return
    }
    if (state.connection.isUp && view.main.power == false) {
        StatusPage(standbyStatus { model.setPower(true) })
        return
    }
    HdmiValuesOnScreen(model)
    Column(Modifier.verticalScroll(rememberScrollState())) {
        Centred {
            Column(Modifier.padding(horizontal = Spacing.page), Arrangement.spacedBy(Spacing.gap)) {
                status?.takeIf { it.steps.isNotEmpty() }?.let { StatusCard(it) }
                val isOutdated = state.connection != ConnectionState.Connected
                StartPage(view, Modifier.alpha(if (isOutdated) OUTDATED_ALPHA else 1f))
            }
        }
    }
}

/** The receiver tells these only when asked, which is worth it only while they can be seen. */
@Composable
private fun HdmiValuesOnScreen(model: ConnectionModel) = DisposableEffect(model) {
    model.showHdmiValues(true)
    onDispose { model.showHdmiValues(false) }
}

@Composable
private fun TopBar(state: AppState, model: ConnectionModel) {
    var isChoosing by rememberSaveable { mutableStateOf(false) }
    Centred(
        Modifier.windowInsetsPadding(
            WindowInsets.safeDrawing.only(WindowInsetsSides.Horizontal + WindowInsetsSides.Top)
        )
    ) {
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
