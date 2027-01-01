package io.github.varitras.denoncontrol.ui.parts

import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.input.pointer.AwaitPointerEventScope
import androidx.compose.ui.input.pointer.PointerEventPass
import androidx.compose.ui.input.pointer.PointerInputChange

/** Whether the finger of [down] stays where it is for [holdTime] milliseconds. */
suspend fun AwaitPointerEventScope.staysDown(down: PointerInputChange, holdTime: Long): Boolean =
    withTimeoutOrNull(holdTime) {
        do {
            val change = awaitPointerEvent(PointerEventPass.Initial).changes.find { it.id == down.id }
            val isStill = change != null && change.pressed &&
                (change.position - down.position).getDistance() < viewConfiguration.touchSlop
        } while (isStill)
    } == null

/** Knows of fingers on keys that repeat, where holding is for the key and not for the tile below it. */
class HeldKeys {
    private var fingers = 0
    val isEmpty get() = fingers == 0

    fun touched() {
        fingers++
    }

    fun letGo() {
        fingers--
    }
}

val LocalHeldKeys = staticCompositionLocalOf { HeldKeys() }
