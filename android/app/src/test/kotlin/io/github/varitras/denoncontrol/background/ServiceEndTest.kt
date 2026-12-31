package io.github.varitras.denoncontrol.background

import io.github.varitras.denoncontrol.receiver.AppState
import io.github.varitras.denoncontrol.receiver.ConnectionState
import io.github.varitras.denoncontrol.receiver.Scenes
import io.github.varitras.denoncontrol.receiver.VolumeState
import io.github.varitras.denoncontrol.receiver.receiverView
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

private const val MINUTE = 60_000L

class ServiceEndTest {
    private val end = ServiceEnd()
    private val on = AppState(
        VolumeState(minimum = -80f),
        ConnectionState.Connected,
        view = receiverView(),
        isOnLockScreen = true
    )

    // Zone 2 plays on.
    private val off = on.copy(view = Scenes.film.copy(main = Scenes.film.main.copy(power = false)))
    private val lost = on.copy(connection = ConnectionState.Waiting(until = 0))

    @Test
    fun `it stays while the receiver is on`() {
        assertNull(end.remaining(on, 0))
        assertNull(end.remaining(on, 600 * MINUTE))
    }

    @Test
    fun `it ends five minutes after the main zone went off, also with zone 2 running`() {
        assertEquals(5 * MINUTE, end.remaining(off, MINUTE))
        assertEquals(1L, end.remaining(off, 6 * MINUTE - 1))
        assertEquals(0L, end.remaining(off, 6 * MINUTE))
    }

    @Test
    fun `switching on again begins the five minutes anew`() {
        end.remaining(off, 0)
        assertNull(end.remaining(on, 4 * MINUTE))
        assertEquals(5 * MINUTE, end.remaining(off, 5 * MINUTE))
    }

    @Test
    fun `it ends five minutes after the connection was lost`() {
        end.remaining(on, 0)
        assertEquals(5 * MINUTE, end.remaining(lost, MINUTE))
        val withoutWifi = lost.copy(connection = ConnectionState.NoWifi)
        assertEquals("the reason may change", 2 * MINUTE, end.remaining(withoutWifi, 4 * MINUTE))
        assertNull(end.remaining(on, 5 * MINUTE))
    }

    @Test
    fun `a receiver that takes the connection and then says nothing is lost all the same`() {
        end.remaining(lost, 0)
        val silent = on.copy(connection = ConnectionState.Reading)
        assertEquals(MINUTE, end.remaining(silent, 4 * MINUTE))
        assertEquals(0L, end.remaining(lost, 5 * MINUTE))
    }

    @Test
    fun `a receiver that is off counts on while it cannot be reached`() {
        end.remaining(off, 0)
        end.remaining(lost, 2 * MINUTE)
        assertEquals(2 * MINUTE, end.remaining(off, 3 * MINUTE))
    }

    @Test
    fun `a phone that slept through the end notices it on waking up`() {
        end.remaining(lost, 0)
        assertEquals(0L, end.remaining(lost, 300 * MINUTE))
    }

    @Test
    fun `without controls on the lock screen it stays for half a minute after the last tap`() {
        val switchedOff = on.copy(isOnLockScreen = false)
        end.tapped(0)
        end.tapped(10_000)
        assertEquals(30_000L, end.remaining(switchedOff, 10_000))
        assertEquals(0L, end.remaining(switchedOff, 40_000))
    }

    @Test
    fun `switching the controls off ends it at once`() {
        assertNull(end.remaining(on, 0))
        assertEquals(0L, end.remaining(on.copy(isOnLockScreen = false), 1))
    }

    @Test
    fun `a tap at the end of the five minutes still has its time`() {
        end.remaining(lost, 0)
        end.tapped(5 * MINUTE - 1_000)
        assertEquals(29_000L, end.remaining(lost, 5 * MINUTE))
    }

    @Test
    fun `without a receiver or the permission nothing keeps it`() {
        end.tapped(0)
        for (connection in listOf(ConnectionState.NoReceiver, ConnectionState.PermissionMissing(canAsk = true))) {
            assertEquals("$connection", 0L, end.remaining(on.copy(connection = connection), 0))
        }
    }
}
