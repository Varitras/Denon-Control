package io.github.varitras.denoncontrol.ui.remote

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.indication
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.selection.toggleable
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.KeyboardArrowLeft
import androidx.compose.material.icons.automirrored.rounded.KeyboardArrowRight
import androidx.compose.material.icons.rounded.KeyboardArrowDown
import androidx.compose.material.icons.rounded.KeyboardArrowUp
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ripple
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.input.pointer.AwaitPointerEventScope
import androidx.compose.ui.input.pointer.PointerEventPass
import androidx.compose.ui.input.pointer.PointerId
import androidx.compose.ui.input.pointer.PointerInputScope
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.isTraversalGroup
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.semantics.traversalIndex
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import io.github.varitras.denoncontrol.R
import io.github.varitras.denoncontrol.core.RemoteKey
import io.github.varitras.denoncontrol.receiver.ReceiverControls
import io.github.varitras.denoncontrol.ui.parts.FittingText
import io.github.varitras.denoncontrol.ui.parts.HeldKeys
import io.github.varitras.denoncontrol.ui.parts.LocalHeldKeys
import io.github.varitras.denoncontrol.ui.parts.staysDown
import io.github.varitras.denoncontrol.ui.theme.Shapes

/** Why the receiver takes no key now. */
enum class RemoteBlock(val reason: Int) {
    NotConnected(R.string.not_connected),
    ReceiverOff(R.string.receiver_off);

    companion object {
        /** [power] is that of the main zone; one not known counts as off. */
        fun of(isConnected: Boolean, power: Boolean?): RemoteBlock? = when {
            !isConnected -> NotConnected
            power != true -> ReceiverOff
            else -> null
        }
    }
}

/** What the remote control shows and whom it tells of its keys. */
class Remote(val block: RemoteBlock?, val isMenuOpen: Boolean, val controls: ReceiverControls)

/** In the order a screen reader goes through them. Those with a [symbol] repeat while they are held. */
private enum class Key(val label: Int, val sends: RemoteKey?, val symbol: ImageVector? = null) {
    Info(R.string.remote_info, RemoteKey.INFO),
    ChannelLevel(R.string.remote_channel_level, RemoteKey.CHANNEL_LEVEL),
    Options(R.string.remote_options, RemoteKey.OPTIONS),
    Up(R.string.remote_up, RemoteKey.UP, Icons.Rounded.KeyboardArrowUp),
    Down(R.string.remote_down, RemoteKey.DOWN, Icons.Rounded.KeyboardArrowDown),
    Left(R.string.remote_left, RemoteKey.LEFT, Icons.AutoMirrored.Rounded.KeyboardArrowLeft),
    Right(R.string.remote_right, RemoteKey.RIGHT, Icons.AutoMirrored.Rounded.KeyboardArrowRight),
    Enter(R.string.remote_enter, RemoteKey.ENTER),
    Back(R.string.back, RemoteKey.BACK),

    /** Opens and closes the receiver's menu. */
    Setup(R.string.remote_setup, sends = null)
}

private val PAD = listOf(
    listOf(null, Key.Up, null),
    listOf(Key.Left, Key.Enter, Key.Right),
    listOf(Key.Back, Key.Down, Key.Setup)
)
private val ALL_KEYS = listOf(listOf(Key.Info, Key.ChannelLevel, Key.Options)) + PAD

/** How many rows of keys the whole remote control has. */
val REMOTE_ROWS = ALL_KEYS.size

/** The receiver's line carries some eight commands a second, those of other apps included. */
private const val REPEAT_MILLISECONDS = 250L

/** On each side of a key; a finger finds it there, too. */
private val KEY_MARGIN = 2.dp

/** Between the outermost keys and the edge of their place. */
val KEYS_EDGE = 6.dp

/** Beside the word on a large key; a small one needs its whole width in large type. */
private val WORD_MARGIN = 6.dp

/** Where the remote control stands: how many keys it has there and how large what is on them. */
enum class KeySize(internal val wordMargin: Dp, internal val symbol: Dp) {
    /** The arrows with the keys around them. */
    SmallTile(wordMargin = 0.dp, symbol = 32.dp),
    LargeTile(WORD_MARGIN, symbol = 32.dp),
    Sheet(WORD_MARGIN, symbol = 56.dp)
}

/** The keys of the receiver's remote control, as large as the place they get. */
@Composable
fun RemoteKeys(remote: Remote, size: KeySize, modifier: Modifier = Modifier) =
    Column(modifier.fillMaxSize().padding(KEYS_EDGE - KEY_MARGIN).semantics { isTraversalGroup = true }) {
        val rows = if (size == KeySize.SmallTile) PAD else ALL_KEYS
        rows.forEach { row ->
            Row(Modifier.weight(1f)) {
                row.forEach { key ->
                    val place = Modifier.weight(1f).fillMaxHeight()
                    if (key == null) Spacer(place) else KeyButton(key, remote, size, place)
                }
            }
        }
    }

@Composable
private fun KeyButton(key: Key, remote: Remote, size: KeySize, modifier: Modifier) {
    val colours = MaterialTheme.colorScheme
    val haptics = LocalHapticFeedback.current
    val touches = remember { MutableInteractionSource() }
    val reason = remote.block?.let { stringResource(it.reason) }
    val isEnabled = remote.block == null
    val isOn = key == Key.Setup && remote.isMenuOpen
    fun press(isHeld: Boolean) {
        haptics.performHapticFeedback(HapticFeedbackType.VirtualKey)
        if (key.sends == null) {
            remote.controls.setMenuOpen(!remote.isMenuOpen)
        } else {
            remote.controls.pressRemoteKey(key.sends, isHeld)
        }
    }

    val button = if (key == Key.Setup) {
        Modifier.toggleable(isOn, touches, indication = null, isEnabled, Role.Switch) { press(isHeld = false) }
    } else {
        Modifier.clickable(touches, indication = null, isEnabled, role = Role.Button) { press(isHeld = false) }
    }
    Box(
        modifier
            .semantics {
                traversalIndex = key.ordinal.toFloat()
                reason?.let { stateDescription = it }
            }
            .then(if (isEnabled && key.symbol != null) Modifier.repeating { press(isHeld = true) } else Modifier)
            .then(button)
            .padding(KEY_MARGIN)
            .clip(Shapes.choice)
            .background(if (isOn) colours.primary else colours.surfaceContainerHighest)
            .indication(touches, ripple()),
        Alignment.Center
    ) {
        val colour = if (isOn) colours.onPrimary else colours.onSurface
        val name = stringResource(key.label)
        if (key.symbol != null) {
            Icon(key.symbol, name, Modifier.size(size.symbol), colour)
        } else {
            FittingText(
                name,
                with(MaterialTheme.typography) { if (size == KeySize.Sheet) titleLarge else labelLarge },
                Modifier.padding(horizontal = size.wordMargin),
                colour,
                textAlign = TextAlign.Center
            )
        }
    }
}

/**
 * Has a key press itself again and again while a finger holds it; the tile below is not picked up then.
 * A short touch is left to the button.
 */
@Composable
private fun Modifier.repeating(press: () -> Unit): Modifier {
    val keys = LocalHeldKeys.current
    val pressNow by rememberUpdatedState(press)
    return pointerInput(keys) { detectHold(keys) { pressNow() } }
}

private suspend fun PointerInputScope.detectHold(keys: HeldKeys, press: () -> Unit) = awaitEachGesture {
    val down = awaitFirstDown(requireUnconsumed = false, pass = PointerEventPass.Initial)
    keys.touched()
    try {
        if (staysDown(down, viewConfiguration.longPressTimeoutMillis)) repeatUntilUp(down.id, press)
    } finally {
        keys.letGo()
    }
}

/** Takes the finger's further way, so that the page does not follow it and letting go is no tap. */
private suspend fun AwaitPointerEventScope.repeatUntilUp(finger: PointerId, press: () -> Unit) {
    var isDown = true
    while (isDown) {
        press()
        withTimeoutOrNull(REPEAT_MILLISECONDS) {
            while (isDown) {
                val event = awaitPointerEvent(PointerEventPass.Initial)
                event.changes.forEach { it.consume() }
                isDown = event.changes.any { it.id == finger && it.pressed }
            }
        }
    }
}
