package io.github.varitras.denoncontrol.receiver

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class ConnectionUsersTest {
    private var now = 0L
    private val users = ConnectionUsers { now }

    @Test
    fun `nobody needs a connection before the first one came`() = assertFalse(users.isNeeded)

    @Test
    fun `the screen is waited for ten seconds`() {
        users.enter(ConnectionUser.Screen)
        assertNull(users.remaining())
        users.leave(ConnectionUser.Screen)
        assertEquals(10_000L, users.remaining())
        now = 9_999
        assertTrue(users.isNeeded)
        now = 10_000
        assertFalse(users.isNeeded)
    }

    @Test
    fun `a closed app and a lock screen without controls are not waited for`() {
        users.enter(ConnectionUser.Screen)
        users.leave(ConnectionUser.Screen, isForGood = true)
        assertFalse(users.isNeeded)
        users.enter(ConnectionUser.LockScreen)
        users.leave(ConnectionUser.LockScreen)
        assertFalse(users.isNeeded)
    }

    @Test
    fun `whoever is left keeps the connection`() {
        users.enter(ConnectionUser.Screen)
        users.enter(ConnectionUser.LockScreen)
        users.leave(ConnectionUser.Screen)
        now = 60_000
        assertNull(users.remaining())
        users.leave(ConnectionUser.LockScreen)
        assertFalse(users.isNeeded)
    }

    @Test
    fun `the last tap counts, also after the screen has gone`() {
        users.leave(ConnectionUser.Tap)
        now = 20_000
        users.leave(ConnectionUser.Tap)
        assertEquals(30_000L, users.remaining())
        users.enter(ConnectionUser.Screen)
        users.leave(ConnectionUser.Screen)
        assertEquals("the longer one", 30_000L, users.remaining())
    }
}
