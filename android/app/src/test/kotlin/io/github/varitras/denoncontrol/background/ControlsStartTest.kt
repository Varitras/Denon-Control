package io.github.varitras.denoncontrol.background

import io.github.varitras.denoncontrol.receiver.AppState
import io.github.varitras.denoncontrol.receiver.ConnectionState
import io.github.varitras.denoncontrol.receiver.VolumeState
import io.github.varitras.denoncontrol.receiver.receiverView
import kotlinx.coroutines.flow.asFlow
import kotlinx.coroutines.flow.count
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Test

class ControlsStartTest {
    private val due = AppState(
        VolumeState(minimum = -80f),
        ConnectionState.Connected,
        view = receiverView(),
        isOnLockScreen = true,
        isVisible = true
    )

    private fun starts(vararg states: AppState): Int {
        var starts = 0
        runTest { starts = controlsStarts(states.asList().asFlow()).count() }
        return starts
    }

    @Test
    fun `they start once, however much the receiver tells`() =
        assertEquals(1, starts(due, due.copy(view = receiverView(volume = -30f)), due))

    @Test
    fun `never without the switch, the app or the receiver`() = assertEquals(
        0,
        starts(
            due.copy(isOnLockScreen = false),
            due.copy(isVisible = false),
            due.copy(connection = ConnectionState.Connecting)
        )
    )

    @Test
    fun `they start again with the next look at the app and with the receiver switched on`() {
        assertEquals(2, starts(due, due.copy(isVisible = false), due))
        val off = due.copy(view = receiverView(power = false))
        assertEquals(2, starts(off, due))
    }
}
