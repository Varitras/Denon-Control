package io.github.varitras.denoncontrol.ui

import android.view.KeyEvent
import android.view.Window
import androidx.activity.compose.LocalActivity
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Add
import androidx.compose.material.icons.rounded.MoreVert
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.RadioButton
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalResources
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.window.DialogWindowProvider
import io.github.varitras.denoncontrol.R
import io.github.varitras.denoncontrol.core.Device
import io.github.varitras.denoncontrol.core.DeviceException
import io.github.varitras.denoncontrol.ui.theme.Shapes
import io.github.varitras.denoncontrol.ui.theme.Sizes
import io.github.varitras.denoncontrol.ui.theme.Spacing

class ReceiversActions(
    val choose: (String) -> Unit,
    val add: () -> Unit,
    /** Old name, new name, and who is told what is wrong with it. */
    val rename: (String, String, (DeviceException?) -> Unit) -> Unit,
    val remove: (String) -> Unit
)

/** All saved receivers, [current] is the one shown. A dialog about one takes the place of the list. */
@Composable
fun ReceiversSheet(devices: List<Device>, current: String?, actions: ReceiversActions, close: () -> Unit) {
    var renamed by remember { mutableStateOf<Device?>(null) }
    var removed by remember { mutableStateOf<Device?>(null) }
    val toRename = renamed
    val toRemove = removed
    when {
        toRename != null -> RenameDialog(toRename, actions.rename, close)
        toRemove != null -> RemoveDialog(toRemove, devices.size == 1, { actions.remove(toRemove.name) }, close)
        else -> DeviceList(devices, current, actions, { renamed = it }, { removed = it }, close)
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun DeviceList(
    devices: List<Device>,
    current: String?,
    actions: ReceiversActions,
    rename: (Device) -> Unit,
    remove: (Device) -> Unit,
    close: () -> Unit
) {
    ModalBottomSheet(close, containerColor = MaterialTheme.colorScheme.surfaceContainerLow) {
        VolumeKeysReachActivity()
        Column(Modifier.verticalScroll(rememberScrollState()).padding(bottom = Spacing.page)) {
            Text(
                stringResource(R.string.receivers),
                Modifier.padding(horizontal = Spacing.section, vertical = Spacing.gap).semantics { heading() },
                style = MaterialTheme.typography.titleLarge
            )
            Column(Modifier.selectableGroup()) {
                devices.forEach { device ->
                    DeviceRow(
                        device,
                        isCurrent = device.name == current,
                        choose = {
                            actions.choose(device.name)
                            close()
                        },
                        rename = { rename(device) },
                        remove = { remove(device) }
                    )
                }
            }
            TextButton(
                {
                    close()
                    actions.add()
                },
                Modifier.padding(horizontal = Spacing.page)
            ) {
                Icon(Icons.Rounded.Add, null, Modifier.padding(end = Spacing.gap))
                Text(stringResource(R.string.receiver_add))
            }
        }
    }
}

@Composable
private fun DeviceRow(device: Device, isCurrent: Boolean, choose: () -> Unit, rename: () -> Unit, remove: () -> Unit) {
    Row(
        Modifier
            .fillMaxWidth()
            .heightIn(min = Sizes.control)
            .selectable(isCurrent, role = Role.RadioButton, onClick = choose)
            .padding(start = Spacing.section, end = Spacing.gap),
        verticalAlignment = Alignment.CenterVertically
    ) {
        RadioButton(isCurrent, onClick = null)
        Column(Modifier.weight(1f).padding(horizontal = Spacing.page, vertical = Spacing.gap)) {
            Text(device.name, style = MaterialTheme.typography.titleMedium)
            Text(
                device.host,
                style = MaterialTheme.typography.bodyMedium,
                color = MaterialTheme.colorScheme.onSurfaceVariant
            )
        }
        DeviceMenu(device, rename, remove)
    }
}

@Composable
private fun DeviceMenu(device: Device, rename: () -> Unit, remove: () -> Unit) {
    var isOpen by remember { mutableStateOf(false) }
    Box {
        IconButton({ isOpen = true }) {
            Icon(Icons.Rounded.MoreVert, stringResource(R.string.receiver_menu, device.name))
        }
        DropdownMenu(isOpen, { isOpen = false }, shape = Shapes.button) {
            listOf(R.string.receiver_rename to rename, R.string.receiver_remove to remove).forEach { (text, act) ->
                DropdownMenuItem(
                    { Text(stringResource(text)) },
                    {
                        isOpen = false
                        act()
                    }
                )
            }
        }
    }
}

@Composable
private fun RenameDialog(
    device: Device,
    rename: (String, String, (DeviceException?) -> Unit) -> Unit,
    close: () -> Unit
) {
    var name by remember { mutableStateOf(device.name) }
    var problem by remember { mutableStateOf<DeviceException?>(null) }
    val resources = LocalResources.current
    AlertDialog(
        close,
        confirmButton = {
            TextButton(
                { rename(device.name, name) { answer -> if (answer == null) close() else problem = answer } }
            ) { Text(stringResource(R.string.receiver_rename)) }
        },
        dismissButton = { TextButton(close) { Text(stringResource(R.string.cancel)) } },
        title = { Text(stringResource(R.string.receiver_rename)) },
        text = {
            VolumeKeysReachActivity()
            OutlinedTextField(
                name,
                {
                    name = it
                    problem = null
                },
                label = { Text(stringResource(R.string.receiver_new_name)) },
                supportingText = problem?.let { { Text(deviceProblemText(resources, it)) } },
                isError = problem != null,
                singleLine = true,
                shape = Shapes.button
            )
        },
        shape = Shapes.tile
    )
}

@Composable
private fun RemoveDialog(device: Device, isLast: Boolean, remove: () -> Unit, close: () -> Unit) = AlertDialog(
    close,
    confirmButton = {
        TextButton(
            {
                remove()
                close()
            }
        ) { Text(stringResource(R.string.receiver_remove)) }
    },
    dismissButton = { TextButton(close) { Text(stringResource(R.string.cancel)) } },
    title = { Text(stringResource(R.string.receiver_remove_question, device.name)) },
    text = {
        VolumeKeysReachActivity()
        if (isLast) Text(stringResource(R.string.receiver_remove_last))
    },
    shape = Shapes.tile
)

/** A sheet or dialog is a window of its own, which would keep the volume keys from the receiver. */
@Composable
private fun VolumeKeysReachActivity() {
    val window = (LocalView.current.parent as? DialogWindowProvider)?.window ?: return
    val activity = LocalActivity.current ?: return
    DisposableEffect(window, activity) {
        val own = window.callback
        window.callback = object : Window.Callback by own {
            override fun dispatchKeyEvent(event: KeyEvent): Boolean = when (event.keyCode) {
                KeyEvent.KEYCODE_VOLUME_UP, KeyEvent.KEYCODE_VOLUME_DOWN -> activity.dispatchKeyEvent(event)
                else -> own.dispatchKeyEvent(event)
            }
        }
        onDispose { window.callback = own }
    }
}
