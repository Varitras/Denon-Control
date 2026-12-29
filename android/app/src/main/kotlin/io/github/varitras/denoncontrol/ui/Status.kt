package io.github.varitras.denoncontrol.ui

import android.os.SystemClock
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Lan
import androidx.compose.material.icons.rounded.PowerSettingsNew
import androidx.compose.material.icons.rounded.ReportProblem
import androidx.compose.material.icons.rounded.Router
import androidx.compose.material.icons.rounded.SyncProblem
import androidx.compose.material.icons.rounded.WifiOff
import androidx.compose.material3.Button
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.produceState
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import io.github.varitras.denoncontrol.R
import io.github.varitras.denoncontrol.receiver.ConnectionState
import io.github.varitras.denoncontrol.ui.theme.Shapes
import io.github.varitras.denoncontrol.ui.theme.Spacing
import kotlinx.coroutines.delay

private const val SECOND = 1000L

/** What Android itself has to do. */
class SystemActions(
    val askForLocalNetwork: () -> Unit,
    val openAppSettings: () -> Unit,
    val openWifiSettings: () -> Unit,
    /** Android's own setting for the language of this app; `null` before Android 13. */
    val openLanguageSettings: (() -> Unit)?,
    val openLink: (String) -> Unit
)

/** What the user can do about the connection. */
class ConnectionActions(val reconnect: () -> Unit, val search: () -> Unit, val resetDevices: () -> Unit)

class Step(val label: String, val take: () -> Unit)

/** Where the app stands, in words, with the next sensible step first. */
class Status(val icon: ImageVector, val title: String, val detail: String? = null, val steps: List<Step> = emptyList())

/** `null` when there is nothing to say. */
@Composable
fun statusOf(connection: ConnectionState, actions: ConnectionActions, system: SystemActions): Status? =
    when (connection) {
        ConnectionState.Starting, ConnectionState.NoReceiver, ConnectionState.Connected -> null

        is ConnectionState.PermissionMissing -> permissionStatus(connection.canAsk, system)

        is ConnectionState.DevicesUnreadable -> Status(
            Icons.Rounded.ReportProblem,
            stringResource(R.string.devices_unreadable),
            steps = listOf(Step(stringResource(R.string.set_up_again), actions.resetDevices))
        )

        ConnectionState.NoWifi -> Status(
            Icons.Rounded.WifiOff,
            stringResource(R.string.wifi_missing),
            stringResource(R.string.wifi_missing_detail),
            listOf(Step(stringResource(R.string.wifi_settings), system.openWifiSettings))
        )

        ConnectionState.Connecting -> Status(Icons.Rounded.Router, stringResource(R.string.connecting))

        ConnectionState.Reading -> Status(Icons.Rounded.Router, stringResource(R.string.updating))

        is ConnectionState.Waiting -> Status(
            Icons.Rounded.SyncProblem,
            stringResource(R.string.unreachable),
            stringResource(R.string.unreachable_next_try, secondsUntil(connection.until)),
            listOf(
                Step(stringResource(R.string.try_now), actions.reconnect),
                Step(stringResource(R.string.search_again), actions.search)
            )
        )
    }

@Composable
private fun permissionStatus(canAsk: Boolean, system: SystemActions): Status {
    val title = stringResource(R.string.permission_title)
    if (canAsk) {
        val next = Step(stringResource(R.string.permission_continue), system.askForLocalNetwork)
        return Status(Icons.Rounded.Lan, title, stringResource(R.string.permission_reason), listOf(next))
    }
    val steps = listOf(
        Step(stringResource(R.string.open_settings), system.openAppSettings),
        Step(stringResource(R.string.permission_ask_again), system.askForLocalNetwork)
    )
    return Status(Icons.Rounded.Lan, title, stringResource(R.string.permission_refused), steps)
}

@Composable
fun standbyStatus(switchOn: () -> Unit) = Status(
    Icons.Rounded.PowerSettingsNew,
    stringResource(R.string.standby),
    steps = listOf(Step(stringResource(R.string.switch_on), switchOn))
)

/** Counts down to [until] on the phone's running time. */
@Composable
private fun secondsUntil(until: Long): Int {
    val seconds by produceState(secondsLeft(until), until) {
        while (true) {
            value = secondsLeft(until)
            if (value == 0) return@produceState
            delay((until - SystemClock.elapsedRealtime()) % SECOND + 1)
        }
    }
    return seconds
}

private fun secondsLeft(until: Long): Int {
    val left = (until - SystemClock.elapsedRealtime()).coerceAtLeast(0)
    return ((left + SECOND - 1) / SECOND).toInt()
}

/** Fills the page while there is nothing else to show, apart from what [below] still has to say. */
@Composable
fun StatusPage(status: Status, modifier: Modifier = Modifier, below: @Composable () -> Unit = {}) {
    val colours = MaterialTheme.colorScheme
    Column(
        modifier.fillMaxSize().verticalScroll(rememberScrollState()).padding(Spacing.section),
        Arrangement.spacedBy(Spacing.page, Alignment.CenterVertically),
        Alignment.CenterHorizontally
    ) {
        Icon(status.icon, null, Modifier.size(56.dp), tint = colours.primary)
        Text(status.title, style = MaterialTheme.typography.headlineSmall, textAlign = TextAlign.Center)
        status.detail?.let {
            Text(it, Modifier.widthIn(max = 420.dp), colours.onSurfaceVariant, textAlign = TextAlign.Center)
        }
        status.steps.forEachIndexed { index, step ->
            if (index == 0) {
                Button(step.take) { Text(step.label) }
            } else {
                OutlinedButton(step.take) { Text(step.label) }
            }
        }
        below()
    }
}

/** Above the values of the last connection. */
@OptIn(ExperimentalLayoutApi::class)
@Composable
fun StatusCard(status: Status, modifier: Modifier = Modifier) {
    val colours = MaterialTheme.colorScheme
    Column(modifier.fillMaxWidth().clip(Shapes.tile).background(colours.surfaceContainerHigh).padding(Spacing.tile)) {
        Row(
            Modifier.semantics { liveRegion = LiveRegionMode.Polite },
            Arrangement.spacedBy(Spacing.page),
            Alignment.CenterVertically
        ) {
            Icon(status.icon, null, tint = colours.primary)
            Text(status.title, style = MaterialTheme.typography.titleMedium)
        }
        status.detail?.let { Text(it, Modifier.padding(start = 40.dp), colours.onSurfaceVariant) }
        FlowRow(Modifier.padding(start = 28.dp)) {
            status.steps.forEach { step -> TextButton(step.take) { Text(step.label) } }
        }
    }
}
