package io.github.varitras.denoncontrol.ui

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.ArrowDropDown
import androidx.compose.material.icons.rounded.PowerSettingsNew
import androidx.compose.material.icons.rounded.SettingsRemote
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.IconButtonDefaults
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.rememberTextMeasurer
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import io.github.varitras.denoncontrol.R
import io.github.varitras.denoncontrol.receiver.AppState
import io.github.varitras.denoncontrol.receiver.ConnectionState
import io.github.varitras.denoncontrol.receiver.ReceiverConnection
import io.github.varitras.denoncontrol.receiver.heading
import io.github.varitras.denoncontrol.ui.parts.FittingText
import io.github.varitras.denoncontrol.ui.theme.Shapes
import io.github.varitras.denoncontrol.ui.theme.Sizes
import io.github.varitras.denoncontrol.ui.theme.Spacing

@Composable
internal fun Receivers(state: AppState, model: ReceiverConnection, close: () -> Unit) {
    val actions = ReceiversActions(model::choose, model::openSetup, model::rename, model::remove)
    ReceiversSheet(state.devices, state.receiver, actions, close)
}

/** There is no [openRemote] where the remote control is on the page. [switcher] stands between the name and the buttons where there is no height for a line of its own. */
@Composable
internal fun TopBar(
    state: AppState,
    model: ReceiverConnection,
    openRemote: (() -> Unit)?,
    switcher: (@Composable (Modifier) -> Unit)? = null
) {
    var isChoosing by rememberSaveable { mutableStateOf(false) }
    Row(Modifier.fillMaxWidth().padding(Spacing.gap), verticalAlignment = Alignment.CenterVertically) {
        BoxWithConstraints(Modifier.weight(1f)) {
            val words = progressText(state.connection).takeIf { state.view != null }?.let { stringResource(it) }
            val name = state.receiver.orEmpty()
            val hasRoom =
                words != null && maxWidth >= widthOf(name, NAME_STYLE) + widthOf(words, PROGRESS_STYLE) + NAME_MARGIN
            Row(verticalAlignment = Alignment.CenterVertically) {
                Box(Modifier.weight(1f)) { ReceiverName(name) { isChoosing = true } }
                if (words != null) Progress(words, hasRoom)
            }
        }
        switcher?.invoke(Modifier.weight(SWITCHER_SHARE))
        openRemote?.let { IconButton(it) { Icon(Icons.Rounded.SettingsRemote, stringResource(R.string.remote)) } }
        PowerButton(state, model::setPower)
    }
    if (isChoosing) Receivers(state, model) { isChoosing = false }
}

@Composable
private fun ReceiverName(name: String, open: () -> Unit) = Row(
    Modifier
        .clip(Shapes.button)
        .clickable(onClickLabel = stringResource(R.string.receivers_switch), role = Role.Button, onClick = open)
        .semantics { heading() }
        .heightIn(min = Sizes.touch)
        .padding(horizontal = Spacing.gap),
    verticalAlignment = Alignment.CenterVertically
) {
    FittingText(name, NAME_STYLE, Modifier.weight(1f, fill = false))
    Icon(Icons.Rounded.ArrowDropDown, null, tint = MaterialTheme.colorScheme.onSurfaceVariant)
}

/** Of the room the name of the receiver has. */
private const val SWITCHER_SHARE = 1.9f
private val NAME_STYLE @Composable get() = MaterialTheme.typography.titleLarge
private val PROGRESS_STYLE @Composable get() = MaterialTheme.typography.bodyMedium

/** The paddings around name and progress, and the arrow between them. */
private val NAME_MARGIN = 56.dp

@Composable
private fun widthOf(text: String, style: TextStyle): Dp {
    val measurer = rememberTextMeasurer()
    return with(LocalDensity.current) { measurer.measure(text, style, maxLines = 1).size.width.toDp() }
}

internal fun progressText(connection: ConnectionState): Int? = when (connection) {
    ConnectionState.Connecting -> R.string.connecting
    ConnectionState.Reading -> R.string.updating
    else -> null
}

/** Passes by itself, so it takes no place from the values that are there already; a sign where the words have no room. */
@Composable
internal fun Progress(words: String, hasRoom: Boolean) {
    if (hasRoom) {
        return Text(
            words,
            Modifier.padding(horizontal = Spacing.gap),
            style = PROGRESS_STYLE,
            color = MaterialTheme.colorScheme.onSurfaceVariant
        )
    }
    CircularProgressIndicator(
        Modifier.padding(Spacing.gap).size(PROGRESS_SIGN).semantics { contentDescription = words },
        strokeWidth = 2.dp
    )
}

private val PROGRESS_SIGN = 18.dp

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
