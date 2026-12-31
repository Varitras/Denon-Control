package io.github.varitras.denoncontrol.background

import io.github.varitras.denoncontrol.receiver.AppState
import io.github.varitras.denoncontrol.receiver.ConnectionState
import io.github.varitras.denoncontrol.receiver.ConnectionUser

/**
 * Knows when the service in the background has nothing left to do. All times are milliseconds on a
 * clock that goes on while the phone sleeps.
 */
class ServiceEnd {
    private var offSince: Long? = null
    private var lostSince: Long? = null
    private var tapEnds = 0L

    fun tapped(now: Long) {
        tapEnds = now + ConnectionUser.Tap.stays
    }

    /** How long the service stays if nothing changes, 0 when it ends now, `null` for no end in sight. */
    fun remaining(state: AppState, now: Long): Long? {
        follow(state, now)
        if (hasNoReceiver(state.connection)) return 0
        val ofTap = (tapEnds - now).coerceAtLeast(0)
        if (!state.isOnLockScreen) return ofTap
        val since = listOfNotNull(offSince, lostSince).minOrNull() ?: return null
        return (since + GIVES_UP - now).coerceAtLeast(ofTap)
    }

    private fun follow(state: AppState, now: Long) {
        // Not before everything is read: some take the connection and then say nothing.
        val isThere = state.connection == ConnectionState.Connected
        lostSince = if (isThere) null else lostSince ?: now
        // A receiver that cannot be reached may still be off.
        if (!isThere) return
        offSince = if (state.view?.main?.power == false) offSince ?: now else null
    }

    private fun hasNoReceiver(connection: ConnectionState) = when (connection) {
        ConnectionState.NoReceiver, is ConnectionState.PermissionMissing, is ConnectionState.DevicesUnreadable -> true
        else -> false
    }

    private companion object {
        /** Milliseconds a receiver may be off or out of reach. */
        const val GIVES_UP = 5 * 60_000L
    }
}
